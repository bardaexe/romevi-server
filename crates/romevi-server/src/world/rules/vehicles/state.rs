// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A vehicle's state the server keeps in its detail (protocol 29): its plate, its engine lock and
//! its dirt.
//! The views carry it to every game that shows the car, and each game puts it on its copy;
//! nothing is ordered.
//!
//! A vehicle's plate is a resource's word (`vehicle:SetPlate`), or the text the game made for it,
//! read back by the game that simulates it (`vehicle.plate`) while no plate is known: once one is
//! known only a resource changes it. Each change is told to the resources
//! (`romevi:vehiclePlateChanged`).
//!
//! A vehicle's dirt is a resource's word (`vehicle:SetDirt`) or what its simulating game read
//! (`vehicle.dirt`), in steps of `romevi_session::entity::DIRT_STEPS`. A reading that comes within
//! [`DIRT_SETTLE`] of a resource's word is not taken, so a report that crossed a wash does not undo
//! it.
//!
//! While a vehicle's engine is locked the server keeps its engine off in what it holds: locking
//! clears it from the body the server keeps, a resource's `SetEngineOn(true)` is refused, and a
//! simulator's report that has it running is stored without it (`Registry::report`).
//!
//! None of these changes raises the vehicle's generation: the simulating game is never made to
//! take the whole body up (which would set a moving car back). The views' detail is the targeted
//! word: each game, the simulating one too, puts only that part on its live copy
//! (`romevi-client` `world/vehicles/state.rs`).
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::{
    Detail, EntityId, Kind, Take, VehicleDetail, dirt_steps, status, take,
};
use romevi_session::handling::Handling;
use romevi_session::packet::MAX_DIRT;
use romevi_session::plate::Plate;
use serde_json::json;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::Refusal;
use crate::world::roster::Requester;
use crate::world::vehicles::{PLATE_CHANGED, event};

/// After a resource set a vehicle's dirt, its simulating game's readings are not taken for this
/// long: one sent before the game put the new dirt on would undo it.
pub(crate) const DIRT_SETTLE: Duration = Duration::from_secs(3);

/// Whether `level` is a dirt level the game has: a number from 0.0 to [`MAX_DIRT`].
fn dirt_level(level: f32) -> bool {
    level.is_finite() && (0.0..=MAX_DIRT).contains(&level)
}

impl<L> World<L> {
    /// What the server decided of vehicle `id` (its radio, engine lock, dirt, plate and
    /// condition, whether it is held or invincible, how it drives); none for an entity that is not a vehicle, or not there.
    pub(crate) fn vehicle_state(&self, id: EntityId) -> Option<VehicleDetail> {
        self.entities
            .get(id)
            .filter(|entity| entity.kind == Kind::Vehicle)
            .map(|entity| entity.detail.vehicle_detail())
    }

    /// Change what the server decided of vehicle `id`.
    pub(super) fn edit_vehicle_state(
        &mut self,
        id: EntityId,
        edit: impl FnOnce(&mut VehicleDetail),
    ) -> Result<(), Refusal> {
        let mut vehicle = self.vehicle_state(id).ok_or(Refusal::Unknown)?;
        edit(&mut vehicle);
        self.entities
            .set_detail(id, |detail| *detail = Detail::vehicle(vehicle))
    }

    /// `vehicle:SetEngineLocked`: lock or unlock vehicle `id`'s engine. Locking clears a running
    /// engine from the body the server keeps, without a new generation: the simulating game
    /// stops its own engine when its views say the lock, and keeps its motion.
    pub(crate) fn lock_engine(&mut self, id: EntityId, locked: bool) -> Result<(), Refusal> {
        self.edit_vehicle_state(id, |vehicle| vehicle.engine_locked = locked)?;
        let running = self
            .entities
            .get(id)
            .is_some_and(|entity| entity.body.flags & status::ENGINE != 0);
        if locked && running {
            self.entities
                .decide_body(id, |body| body.flags &= !status::ENGINE)?;
        }
        Ok(())
    }

    /// `vehicle:SetFireproof`: vehicle `id` catches no fire and does not blow up of itself in
    /// any game, or does again. The views carry it; a fire or an explosion a game claims of it
    /// is refused meanwhile (`World::vehicle_claim`).
    pub(crate) fn set_fireproof(&mut self, id: EntityId, on: bool) -> Result<(), Refusal> {
        self.edit_vehicle_state(id, |vehicle| vehicle.fireproof = on)
    }

    /// `vehicle:SetFrozen`: vehicle `id` is held where the server has it in every game, or let go.
    /// Its simulating game takes that place up, standing still: at speed its own car is further
    /// on by then.
    pub(crate) fn set_vehicle_frozen(&mut self, id: EntityId, on: bool) -> Result<(), Refusal> {
        let was = self.vehicle_state(id).ok_or(Refusal::Unknown)?.frozen;
        self.edit_vehicle_state(id, |vehicle| vehicle.frozen = on)?;
        if on && !was {
            let place = Take::parts(take::POSITION | take::HEADING | take::TILT | take::VELOCITY);
            self.entities
                .change(id, place, |body| body.velocity = [0.0; 3])?;
        }
        Ok(())
    }

    /// `vehicle:SetInvincible`: nothing damages vehicle `id` in any game, or things do again.
    /// Health, parts, fires and explosions a game says of it are not taken meanwhile; a
    /// resource's are.
    pub(crate) fn set_vehicle_invincible(&mut self, id: EntityId, on: bool) -> Result<(), Refusal> {
        self.edit_vehicle_state(id, |vehicle| vehicle.invincible = on)
    }

    /// `vehicle:SetHandling`: vehicle `id` drives this way in every game, whoever drives. The
    /// bounds of what a game may report of its place grow with its top speed.
    pub(crate) fn set_handling(&mut self, id: EntityId, handling: Handling) -> Result<(), Refusal> {
        if !handling.valid() {
            return Err(Refusal::State);
        }
        self.edit_vehicle_state(id, |vehicle| vehicle.handling = handling)
    }

    /// How much farther than usual player `id` may get in the same time, by the vehicle they
    /// sit in.
    pub(crate) fn faster(&self, id: PlayerId) -> f32 {
        const AS_USUAL: f32 = 1.0;
        self.entities
            .seat_of(id.get())
            .and_then(|(vehicle, _)| self.vehicle_state(vehicle))
            .map_or(AS_USUAL, |vehicle| vehicle.handling.faster())
    }

    /// Whether `member`'s game holds its seat and simulates vehicle `entity` (none otherwise):
    /// the only game whose readings of the car are taken.
    pub(super) fn simulated_by(&self, member: &Requester, entity: u32) -> Option<EntityId> {
        let held = self
            .seats
            .get(&member.id)
            .is_some_and(|seat| seat.connection == member.connection);
        let id = EntityId::new(u64::from(entity))?;
        let found = self.entities.get(id)?;
        (held && found.kind == Kind::Vehicle && found.simulator == Some(member.id)).then_some(id)
    }

    /// Vehicle `id`'s plate is `plate` for every game; the resources are told when it changed.
    fn put_plate(&mut self, id: EntityId, plate: Plate) -> Result<Decisions, Refusal> {
        let previous = self.vehicle_state(id).ok_or(Refusal::Unknown)?.plate;
        let mut decisions = Decisions::default();
        if previous == Some(plate) {
            return Ok(decisions);
        }
        self.edit_vehicle_state(id, |vehicle| vehicle.plate = Some(plate))?;
        let body = json!({
            "vehicle": id.get(),
            "plate": plate.as_str(),
            "previous": previous.map(|previous| previous.as_str().to_owned()),
        });
        decisions
            .resources
            .extend(event(PLATE_CHANGED, body).map(|event| (0, event)));
        Ok(decisions)
    }

    /// `vehicle:SetPlate`: vehicle `id`'s plate is `plate` for every game.
    pub(crate) fn set_plate(&mut self, id: EntityId, plate: Plate) -> Result<Decisions, Refusal> {
        self.put_plate(id, plate)
    }

    /// `vehicle.plate`: the game that simulates vehicle `entity` read the plate the game made for
    /// it. Taken only from that game, while no plate is known, and only a text that is a plate
    /// (as it is: not trimmed or upper-cased); anything else is let go without an answer.
    pub(crate) fn read_plate(
        &mut self,
        member: &Requester,
        (entity, text): (u32, &str),
    ) -> Result<Decisions, romevi_session::Error> {
        let Some(id) = self.simulated_by(member, entity) else {
            return Ok(Decisions::default());
        };
        let known = self
            .vehicle_state(id)
            .is_some_and(|vehicle| vehicle.plate.is_some());
        match Plate::new(text) {
            Ok(plate) if !known => Ok(self.put_plate(id, plate).unwrap_or_default()),
            _ => Ok(Decisions::default()),
        }
    }

    /// `vehicle:SetDirt`: vehicle `id`'s dirt is `level` (0.0 clean to 1.0) for every game.
    pub(crate) fn set_dirt(
        &mut self,
        id: EntityId,
        level: f32,
        now: Instant,
    ) -> Result<(), Refusal> {
        if !dirt_level(level) {
            return Err(Refusal::State);
        }
        self.edit_vehicle_state(id, |vehicle| vehicle.dirt = Some(dirt_steps(level)))?;
        if let Some(entity) = self.entities.get_mut(id) {
            entity.dirt_decided = Some(now);
        }
        Ok(())
    }

    /// `vehicle.dirt`: the game that simulates vehicle `entity` read its dirt `level`. Taken only
    /// from that game, for a level the game has, and not within [`DIRT_SETTLE`] of a resource's
    /// word; anything else is let go without an answer, as the game says it again.
    pub(crate) fn read_dirt(
        &mut self,
        member: &Requester,
        (entity, level): (u32, f32),
        now: Instant,
    ) -> Result<Decisions, romevi_session::Error> {
        let Some(id) = self.simulated_by(member, entity) else {
            return Ok(Decisions::default());
        };
        let settling = self
            .entities
            .get(id)
            .and_then(|entity| entity.dirt_decided)
            .is_some_and(|decided| now.saturating_duration_since(decided) < DIRT_SETTLE);
        if dirt_level(level) && !settling {
            let _ = self.edit_vehicle_state(id, |vehicle| vehicle.dirt = Some(dirt_steps(level)));
        }
        Ok(Decisions::default())
    }

    /// `vehicle:SetEngineOn`: start or stop vehicle `id`'s engine by the server's word, which its
    /// simulating game takes up. A locked engine is not started ([`Refusal::EngineLocked`]).
    pub(crate) fn set_engine_on(&mut self, id: EntityId, on: bool) -> Result<(), Refusal> {
        let vehicle = self.vehicle_state(id).ok_or(Refusal::Unknown)?;
        if on && vehicle.engine_locked {
            return Err(Refusal::EngineLocked);
        }
        self.entities.change(id, Take::parts(take::ENGINE), |body| {
            if on {
                body.flags |= status::ENGINE;
            } else {
                body.flags &= !status::ENGINE;
            }
        })
    }
}
