// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources do with entities, the server's side: an entity read or changed directly under
//! the world's lock (nothing to decide or tell), and the `World` rules resources call, each given
//! the time and the owner's limits and carried out.
use romevi_guard_api::facts::effect;
use romevi_session::PlayerId;
use std::time::{Duration, Instant};

#[cfg(test)]
use romevi_session::entity::Kind;
use romevi_session::entity::{Body, EntityId, ObjectDetail, PedDetail, Role, Take, Task};
use romevi_session::order::ClearZone;

use crate::app::{Hub, Requester};
use crate::world::entities::{Entity, Orphan, Refusal};
use crate::world::peds::NoFall;
use crate::world::rules::street_clear::ClearRefusal;
use crate::world::rules::vehicles::fuel::Reading;
use crate::world::rules::vehicles::repair_service::StationRepair;

impl Hub {
    /// Read an entity.
    pub(crate) fn with_entity<T>(
        &self,
        id: EntityId,
        read: impl FnOnce(&Entity) -> T,
    ) -> Option<T> {
        self.world(|world| world.entities.get(id).map(read))
    }

    /// What `pick` makes of the entities around `at`: all within `radius`, and some a little
    /// farther.
    pub(crate) fn entities_near<T>(
        &self,
        at: [f32; 3],
        radius: f32,
        pick: impl FnMut(&Entity) -> Option<T>,
    ) -> Vec<T> {
        self.world(|world| world.entities.near(at, radius).filter_map(pick).collect())
    }

    /// Every vehicle, by id.
    #[cfg(test)]
    pub(crate) fn vehicles(&self) -> Vec<EntityId> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby
            .entities
            .all()
            .filter(|entity| entity.kind == Kind::Vehicle)
            .map(|entity| entity.id)
            .collect()
    }

    /// Change an entity's state: the server's word over its simulator's.
    pub(crate) fn change_entity(
        &self,
        id: EntityId,
        take: Take,
        edit: impl FnOnce(&mut Body),
    ) -> Result<(), Refusal> {
        self.world(|world| world.entities.change(id, take, edit))?;
        self.observe_entity(id, effect::MOVES | effect::VELOCITY, None);
        Ok(())
    }

    /// `entity:SetPosition`: entity `id` at `position`, taken up by its simulating game; a ped
    /// walking about stands there.
    pub(crate) fn place_entity(&self, id: EntityId, position: [f32; 3]) -> Result<(), Refusal> {
        let now = Instant::now();
        self.decide(|world| world.place_entity(id, position, now))?;
        self.observe_entity(id, effect::MOVES | effect::VELOCITY, Some(position));
        Ok(())
    }

    pub(crate) fn lock_vehicle(&self, id: EntityId, locked: bool) -> Result<(), Refusal> {
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.set_locked(id, locked)
    }

    /// `vehicle:SetEngineOn`: start or stop vehicle `id`'s engine; refused while it is locked.
    pub(crate) fn set_engine_on(&self, id: EntityId, on: bool) -> Result<(), Refusal> {
        self.world(|world| world.set_engine_on(id, on))
    }

    /// `vehicle:SetEngineLocked`: lock or unlock vehicle `id`'s engine; the views carry it.
    pub(crate) fn lock_vehicle_engine(&self, id: EntityId, locked: bool) -> Result<(), Refusal> {
        self.world(|world| world.lock_engine(id, locked))
    }

    /// `vehicle:SetFireproof`: vehicle `id` catches no fire and does not blow up of itself, or
    /// does again; the views carry it.
    pub(crate) fn set_vehicle_fireproof(&self, id: EntityId, on: bool) -> Result<(), Refusal> {
        self.world(|world| world.set_fireproof(id, on))?;
        self.observe_held();
        Ok(())
    }

    /// `vehicle:SetFrozen`: vehicle `id` is held in place in every game, or let go.
    pub(crate) fn set_vehicle_frozen(&self, id: EntityId, on: bool) -> Result<(), Refusal> {
        self.world(|world| world.set_vehicle_frozen(id, on))?;
        self.observe_held();
        Ok(())
    }

    /// `vehicle:SetInvincible`: nothing damages vehicle `id` in any game, or things do again.
    pub(crate) fn set_vehicle_invincible(&self, id: EntityId, on: bool) -> Result<(), Refusal> {
        self.world(|world| world.set_vehicle_invincible(id, on))?;
        self.observe_held();
        Ok(())
    }

    /// `vehicle:SetHandling`: how vehicle `id` drives, in every game.
    pub(crate) fn set_vehicle_handling(
        &self,
        id: EntityId,
        handling: romevi_session::handling::Handling,
    ) -> Result<(), Refusal> {
        self.world(|world| world.set_handling(id, handling))?;
        self.observe_held();
        Ok(())
    }

    /// `vehicle:SetPlate`: vehicle `id`'s plate for every game; the views carry it, and the
    /// resources hear of the change.
    pub(crate) fn set_vehicle_plate(
        &self,
        id: EntityId,
        plate: romevi_session::plate::Plate,
    ) -> Result<(), Refusal> {
        self.decide(|world| world.set_plate(id, plate))
    }

    /// `vehicle:SetCondition`: exactly these parts of vehicle `id` are broken in every game; the
    /// views carry it, and the resources hear of the change.
    pub(crate) fn set_vehicle_condition(
        &self,
        id: EntityId,
        broken: romevi_session::condition::VehicleCondition,
    ) -> Result<(), Refusal> {
        self.decide(|world| world.set_condition(id, broken))
    }

    /// `vehicle:Repair`: vehicle `id` is whole again in every game.
    pub(crate) fn repair_vehicle(&self, id: EntityId) -> Result<(), Refusal> {
        self.decide(|world| world.repair_vehicle(id))?;
        self.observe_entity(id, effect::VEHICLE, None);
        Ok(())
    }

    /// `vehicle.repaired`: `member`'s game says the game's own Repair at a gas station mended
    /// `entity`. Mended for every game when it counts (`gas_stations` and
    /// `vehicle_repair_service` on for that player, the car at a station beside them); otherwise
    /// nothing is said. Its price is the game's own, booked as any other change of its money.
    pub(crate) fn repaired(&self, member: &Requester, entity: u32) {
        let features = self.features_for(member.id);
        let open = StationRepair::of(|name| features.switch(name)).open();
        let now = self.moment().now;
        let decisions = self.world(|world| world.judge_repair_service(member, entity, open, now));
        self.dispatch(decisions);
    }

    /// `vehicle:SetDirt`: vehicle `id`'s dirt for every game; the views carry it.
    pub(crate) fn set_vehicle_dirt(&self, id: EntityId, level: f32) -> Result<(), Refusal> {
        let now = Instant::now();
        self.world(|world| world.set_dirt(id, level, now))
    }

    /// `vehicle:SetFuel`: what is in vehicle `id`'s tank for every game; the views carry it.
    pub(crate) fn set_vehicle_fuel(&self, id: EntityId, level: f32) -> Result<(), Refusal> {
        let now = Instant::now();
        self.world(|world| world.set_fuel(id, level, now))
    }

    /// `member`'s game read the tank of a vehicle it simulates.
    pub(crate) fn fuel_read(&self, member: &Requester, reading: Reading) {
        let fuel_use = self.world_settings().fuel_use;
        let now = self.moment().now;
        let decisions = self.world(|world| world.read_fuel(member, reading, fuel_use, now));
        self.dispatch(decisions);
    }

    /// `vehicle:SetAlarm`: start or end vehicle `id`'s alarm in every game; the views carry it.
    pub(crate) fn set_vehicle_alarm(&self, id: EntityId, on: bool) -> Result<(), Refusal> {
        let now = Instant::now();
        self.decide(|world| world.set_alarm(id, on, now))
    }

    /// `vehicle:SetRadioStation`: tune vehicle `id`'s radio; the views carry it.
    pub(crate) fn set_radio(&self, id: EntityId, station: u32) -> Result<(), Refusal> {
        self.world(|world| world.set_radio(id, station))
    }

    /// `vehicle:SetEmergency`: make vehicle `id` an emergency vehicle or an ordinary one; the
    /// views carry it.
    pub(crate) fn set_emergency(&self, id: EntityId, on: bool) -> Result<(), Refusal> {
        self.world(|world| world.set_emergency(id, on))
    }

    pub(crate) fn set_orphan(&self, id: EntityId, orphan: Orphan) -> Result<(), Refusal> {
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.set_orphan(id, orphan)
    }

    /// The vehicle and seat `player` has.
    pub(crate) fn vehicle_of(&self, player: PlayerId) -> Option<(EntityId, i8)> {
        self.world(|world| world.entities.seat_of(player))
    }

    /// `DeleteEntity`: whether it was there.
    pub(crate) fn delete_entity(&self, id: EntityId) -> bool {
        self.decide(|world| world.delete_entity(id).ok_or(()))
            .is_ok()
    }

    /// Every entity of `kind`, by id.
    #[cfg(test)]
    pub(crate) fn entities_of(&self, kind: Kind) -> Vec<EntityId> {
        self.world(|world| world.entities_of(kind))
    }

    // What resources make and change: each call is given the time and the owner's limits, runs
    // the `World` rule under the one lock, and carries out what it decided.

    /// `CreateVehicle`: a vehicle at rest at `body`, brought in by `resource` within its limits.
    pub(crate) fn create_vehicle(
        &self,
        resource: &str,
        model: u64,
        body: &Body,
    ) -> Result<EntityId, Refusal> {
        let limits = self.resource_limits();
        self.decide_returning(|world| world.create_vehicle(resource, model, body, limits))
    }

    /// `CreatePed`: a ped at rest at `at`, with all its health.
    pub(crate) fn create_ped(
        &self,
        resource: &str,
        model: u64,
        at: [f32; 3],
        heading: f32,
    ) -> Result<EntityId, Refusal> {
        let limits = self.resource_limits();
        self.decide_returning(|world| world.create_ped(resource, model, (at, heading), limits))
    }

    /// `CreateObject` and the like: an object for `detail`'s role at `at`; a pickup comes back
    /// `respawn` after it is taken.
    pub(crate) fn create_object(
        &self,
        resource: &str,
        model: u64,
        (at, heading): ([f32; 3], f32),
        detail: ObjectDetail,
        respawn: Option<Duration>,
    ) -> Result<EntityId, Refusal> {
        let limits = self.resource_limits();
        self.decide_returning(|world| {
            world.create_object(resource, (model, at, heading), (detail, respawn), limits)
        })
    }

    /// `Door`: door `hash` of `model` at `at`, the resource's.
    pub(crate) fn add_door(
        &self,
        resource: &str,
        hash: u32,
        model: u64,
        at: [f32; 3],
    ) -> Result<EntityId, Refusal> {
        let limits = self.resource_limits();
        self.decide_returning(|world| world.add_door(resource, (hash, model, at), limits))
    }

    /// Door `hash` leaves the world: whether it was there.
    pub(crate) fn remove_door(&self, hash: u32) -> bool {
        self.decide(|world| world.remove_door(hash).ok_or(()))
            .is_ok()
    }

    /// Whether door `hash` is locked; none when there is no such door.
    pub(crate) fn door_locked(&self, hash: u32) -> Option<bool> {
        self.world(|world| world.door_locked(hash))
    }

    pub(crate) fn lock_door(&self, hash: u32, locked: bool) -> Result<(), Refusal> {
        self.world(|world| world.lock_door(hash, locked))
    }

    /// `door:SetOpen`: hold door `hash` `open` percent open, there after `lasts`.
    pub(crate) fn hold_door(
        &self,
        hash: u32,
        open: Option<i8>,
        lasts: Option<Duration>,
    ) -> Result<(), Refusal> {
        self.world(|world| world.hold_door(hash, (open, lasts), Instant::now()))
    }

    /// How far open door `hash` is held, in percent; none when it is not.
    pub(crate) fn door_held(&self, hash: u32) -> Option<i8> {
        self.world(|world| world.door_held(hash))
    }

    /// Set or clear `flag` of object `id` (of `role`, when given).
    pub(crate) fn set_object_flag(
        &self,
        id: EntityId,
        role: Option<Role>,
        flag: u8,
        on: bool,
    ) -> Result<(), Refusal> {
        self.world(|world| world.set_object_flag(id, role, flag, on))
    }

    /// Give vehicle `id` a look (`None`: take its look away); every game is told.
    pub(crate) fn set_vehicle_look(
        &self,
        id: EntityId,
        look: Option<romevi_session::VehicleLook>,
    ) -> Result<(), Refusal> {
        self.decide(|world| match look {
            Some(look) => world.set_vehicle_look(id, look),
            None => world.clear_vehicle_look(id),
        })
    }

    /// These parts go on vehicle `id` and these come off; every game is told.
    pub(crate) fn change_vehicle_parts(
        &self,
        id: EntityId,
        change: (Vec<u32>, Vec<u32>),
    ) -> Result<(), Refusal> {
        self.decide(|world| world.change_vehicle_parts(id, change))
    }

    /// Vehicle `id` wears a livery on a layer, or none; every game is told.
    pub(crate) fn set_vehicle_livery(
        &self,
        id: EntityId,
        livery: (usize, Option<u32>),
    ) -> Result<(), Refusal> {
        self.decide(|world| world.set_vehicle_livery(id, livery))
    }

    /// Vehicle `id`, just made, has the version and the parts it was put away with.
    pub(crate) fn restore_vehicle_parts(
        &self,
        id: EntityId,
        parts: (u32, Vec<u32>),
    ) -> Result<(), Refusal> {
        self.decide(|world| world.restore_vehicle_parts(id, parts))
    }

    /// Everything on vehicle `id`, by the games' readings and what resources changed since; none before
    /// the first reading.
    pub(crate) fn vehicle_parts(&self, id: EntityId) -> Option<Vec<u32>> {
        self.world(|world| world.vehicle_parts.everything(id))
    }

    /// Vehicle `id`'s livery on `layer`; none for none, and while none is known.
    pub(crate) fn vehicle_livery(&self, id: EntityId, layer: usize) -> Option<u32> {
        let liveries = self.world(|world| world.vehicle_parts.liveries(id))?;
        liveries.get(layer).copied().filter(|part| *part != 0)
    }

    /// Vehicle `id`'s look, none when it has none.
    pub(crate) fn vehicle_look(&self, id: EntityId) -> Option<romevi_session::VehicleLook> {
        self.world(|world| world.vehicle_looks.get(id).cloned())
    }

    /// Give ped `id` a look (`None`: take its look away); every game is told.
    pub(crate) fn set_ped_look(
        &self,
        id: EntityId,
        look: Option<romevi_session::Look>,
    ) -> Result<(), Refusal> {
        self.decide(|world| match look {
            Some(look) => world.set_ped_look(id, look),
            None => world.clear_ped_look(id),
        })
    }

    /// Ped `id`'s look, none when it has none.
    pub(crate) fn ped_look(&self, id: EntityId) -> Option<romevi_session::Look> {
        self.world(|world| world.ped_looks.get(id).cloned())
    }

    /// Wreck vehicle `id` by the server's word.
    pub(crate) fn wreck_vehicle(&self, id: EntityId) -> Result<(), Refusal> {
        self.decide(|world| world.wreck_vehicle(id))
    }

    /// Change what the server decided of ped `id`.
    pub(crate) fn set_ped(
        &self,
        id: EntityId,
        edit: impl FnOnce(&mut PedDetail),
    ) -> Result<(), Refusal> {
        self.world(|world| world.set_ped(id, edit))
    }

    /// Give ped `id` a task.
    pub(crate) fn give_task(&self, id: EntityId, task: Task) -> Result<(), Refusal> {
        let now = Instant::now();
        self.decide(|world| world.give_task(id, task, now))
    }

    /// `ped:KnockDown`: ped `id` falls for `ms` milliseconds, or why it does not.
    pub(crate) fn knock_down(&self, id: EntityId, ms: u16) -> Result<(), NoFall> {
        let now = Instant::now();
        self.decide(|world| world.knock_down(id, ms, now))
    }

    /// `ped:SetFightStyle`: ped `id` fights in `style` (its hash; 0 its own way).
    pub(crate) fn set_fight_style(&self, id: EntityId, style: u32) -> Result<(), Refusal> {
        self.decide(|world| world.set_fight_style(id, style))
    }

    /// Put ped `id` in `seat` of `vehicle`.
    pub(crate) fn put_ped_in_vehicle(
        &self,
        id: EntityId,
        vehicle: EntityId,
        seat: i8,
    ) -> Result<(), Refusal> {
        let now = Instant::now();
        self.decide(|world| world.put_ped_in_vehicle(id, (vehicle, seat), now))
    }

    pub(crate) fn set_ped_health(&self, id: EntityId, health: f32) -> Result<(), Refusal> {
        self.decide(|world| world.set_ped_health(id, health))
    }

    /// `ped:Revive`: a dead ped lives again, with `health` or its maximum.
    pub(crate) fn revive_ped(&self, id: EntityId, health: Option<f32>) -> Result<(), Refusal> {
        let now = Instant::now();
        self.decide(|world| world.revive_ped(id, health, now))
    }

    pub(crate) fn set_ped_armour(&self, id: EntityId, armour: f32) -> Result<(), Refusal> {
        self.world(|world| world.set_ped_armour(id, armour))
    }

    /// A relationship group named `name`: its hash.
    pub(crate) fn add_group(&self, name: &str) -> Result<u32, Refusal> {
        self.decide_returning(|world| world.add_group(name))
    }

    /// How `group` feels about `other` (none: as the game has it).
    pub(crate) fn set_relationship(
        &self,
        relation: Option<u8>,
        group: u32,
        other: u32,
    ) -> Result<(), Refusal> {
        self.decide(|world| world.set_relationship(relation, group, other))
    }

    /// How `group` feels about `other`, as resources set it.
    pub(crate) fn relationship(&self, group: u32, other: u32) -> Option<u8> {
        self.world(|world| world.relationship(group, other))
    }

    /// `SetStreetModelAllowed(model, allowed)` from `resource`.
    pub(crate) fn set_street_model_allowed(
        &self,
        resource: &str,
        model: Option<u64>,
        allowed: bool,
    ) {
        self.world(|world| world.set_street_model_allowed(resource, model, allowed));
    }

    /// Whether a resource keeps `model` out of the streets.
    #[cfg(test)]
    pub(crate) fn street_model_refused(&self, model: u64) -> bool {
        self.world(|world| world.street_model_refused(model))
    }

    /// `Streets.AddClearZone(name, zone)` (`Some`) or `Streets.RemoveClearZone(name)` (`None`)
    /// from `resource`: whether the name had a place before. Every game is told at the
    /// registry's next round.
    pub(crate) fn set_street_clear(
        &self,
        resource: &str,
        name: &str,
        zone: Option<ClearZone>,
    ) -> Result<bool, ClearRefusal> {
        self.world(|world| world.set_street_clear(resource, name, zone))
    }

    /// `Streets.GetClearZones()`: `resource`'s places kept clear, by name.
    pub(crate) fn street_clear_zones(&self, resource: &str) -> Vec<(String, ClearZone)> {
        self.world(|world| world.street_clear_zones(resource))
    }

    /// `World.GetMapObjects`: the map's held objects of `bucket` within `radius` of `centre`,
    /// nearest first.
    pub(crate) fn map_objects(
        &self,
        bucket: u32,
        centre: [f32; 3],
        radius: f32,
    ) -> Vec<romevi_session::map_object::MapObject> {
        self.world(|world| world.map_objects_within(bucket, centre, radius))
    }

    /// `World.SetMapObject`: the server's word on one object of the map, told to the games near
    /// it.
    pub(crate) fn set_map_object(
        &self,
        bucket: u32,
        object: romevi_session::map_object::MapObject,
    ) {
        let decisions = self.world(|world| world.set_map_object(bucket, object, Instant::now()));
        self.dispatch(decisions);
    }

    /// `World.ResetMapObjects`: every held object of `bucket` within the area (all without one)
    /// put back; how many.
    pub(crate) fn reset_map_objects(&self, bucket: u32, area: Option<([f32; 3], f32)>) -> usize {
        let (count, decisions) = self.world(|world| world.reset_map_objects(bucket, area));
        self.dispatch(decisions);
        count
    }
}
