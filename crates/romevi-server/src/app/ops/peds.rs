// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Peds that resources create, the hub's side (`world::peds` holds the relationship groups,
//! the damage rules and the events): hits taken on peds, creation within the resources'
//! limits, tasks, health and relationship groups.
use std::time::Instant;

use romevi_session::entity::{Body, Detail, EntityId, Kind, PedDetail, Task, ped, ped_flag};
use romevi_session::{Error, PlayerId, resource::Event};
use serde_json::json;

use crate::app::{Hub, Lobby, Requester};
use crate::world::decisions::Decisions;
use crate::world::entities::{self, Happening, Origin, Refusal, Removal, holder};
use crate::world::fights;
use crate::world::peds::{
    Blow, MAX_GROUP_NAME, MAX_GROUPS, MAX_RELATIONS, PED_DAMAGED, TASK_ENDED, created, died_event,
    source,
};

/// Whom an order about ped `id` goes to: its simulating game, `other`'s, and every game that has
/// it in view.
pub(crate) fn watchers(lobby: &Lobby, id: EntityId, other: PlayerId) -> Vec<PlayerId> {
    let mut watchers = vec![other];
    watchers.extend(lobby.entities.get(id).and_then(|entity| entity.simulator));
    watchers.extend(
        lobby
            .seats
            .iter()
            .filter(|(_, seat)| {
                seat.viewer
                    .lock()
                    .is_ok_and(|viewer| viewer.entities_in_range().contains(&id))
            })
            .map(|(player, _)| *player),
    );
    watchers.sort();
    watchers.dedup();
    watchers
}

/// Lower ped `id`'s health by a hit the referee took, and order and tell it.
pub(crate) fn hurt(
    lobby: &mut Lobby,
    id: EntityId,
    blow: Blow,
    now: Instant,
    decisions: &mut Decisions,
) {
    let Some(entity) = lobby.entities.get_mut(id) else {
        return;
    };
    let (health, max) = entity.health();
    let amount = blow.points / 100.0 * max;
    let left = (health - amount).max(0.0);
    let killed = left <= 0.0 && !entity.dead();
    entity.life.last_hurt = Some((blow.attacker, blow.weapon, now));
    let _ = lobby.entities.decide_body(id, |body| {
        body.engine = left;
        if killed {
            body.flags |= ped::DEAD;
        }
    });
    let watchers = watchers(lobby, id, blow.claimant);
    if let Ok(event) = Event::new(
        fights::DAMAGE,
        vec![json!({
            "target": id.get(),
            "attacker": blow.attacker,
            "weapon": blow.weapon,
            "damage": amount,
            "health": left,
            "dead": killed,
            "bone": blow.bone,
        })],
    ) {
        decisions.order(watchers, &event);
    }
    if let Ok(event) = Event::new(
        PED_DAMAGED,
        vec![json!({
            "ped": id.get(),
            "attacker": blow.attacker,
            "weapon": blow.weapon,
            "damage": amount,
            "health": left,
            "bone": blow.bone,
            "part": fights::part(blow.bone),
        })],
    ) {
        decisions.resources.push((source(blow.attacker), event));
    }
    if killed {
        decisions
            .resources
            .extend(died_event(id, Some(blow.attacker), blow.weapon, blow.bone));
    }
}

impl Hub {
    /// How many entities, and peds, one resource may have in the world:
    /// `resource_entity_limit` and `resource_ped_limit`.
    pub(crate) fn resource_limits(&self) -> (usize, usize) {
        let read = |name: &str| {
            self.convars
                .read()
                .ok()
                .and_then(|convars| convars.get(name)?.trim().parse::<usize>().ok())
        };
        (
            read("resource_entity_limit").unwrap_or(entities::DEFAULT_RESOURCE_LIMIT),
            read("resource_ped_limit").unwrap_or(entities::DEFAULT_RESOURCE_PEDS),
        )
    }

    /// Bring an entity a resource made into the world, within the resource's limits; resources
    /// hear `romevi:entityCreated`.
    pub(crate) fn create_for(
        &self,
        resource: &str,
        kind: Kind,
        model: u64,
        body: &Body,
        detail: Detail,
    ) -> Result<EntityId, Refusal> {
        let (limit, peds) = self.resource_limits();
        let id = {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let (made, made_peds) = lobby.entities.made_by(resource);
            if made >= limit || (kind == Kind::Ped && made_peds >= peds) {
                return Err(Refusal::Limit);
            }
            lobby.entities.create_with(
                kind,
                model,
                body,
                Origin::Resource(resource.to_owned()),
                detail,
            )?
        };
        let mut decisions = Decisions::default();
        decisions
            .resources
            .extend(created(id, kind, model, resource));
        self.send(decisions);
        Ok(id)
    }

    /// `CreatePed`: a ped at rest at `at`, with all its health.
    pub(crate) fn create_ped(
        &self,
        resource: &str,
        model: u64,
        at: [f32; 3],
        heading: f32,
    ) -> Result<EntityId, Refusal> {
        let detail = PedDetail::default();
        let body = Body {
            engine: f32::from(detail.max_health),
            body: 0.0,
            ..Body::at(at, heading)
        };
        self.create_for(resource, Kind::Ped, model, &body, Detail::Ped(detail))
    }

    /// Resource `name` stopped: what it made (vehicles, peds, objects) leaves the world, but what
    /// it keeps by its orphan mode (2, `SetEntityOrphanMode`).
    pub(crate) fn resource_stopped(&self, name: &str) {
        // The models it kept out of the streets may come back, and the rules it set for fights,
        // explosions, projectiles and fire go.
        self.set_street_model_allowed(name, None, true);
        self.rules
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stopped(name);
        self.blasts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .rules
            .stopped(name);
        let mut happenings = Vec::new();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            for id in lobby.entities.of_resource(name) {
                if lobby.entities.get(id).is_some_and(|entity| !entity.kept()) {
                    happenings.extend(lobby.entities.take_out(id, Removal::ResourceStopped));
                }
            }
        }
        if !happenings.is_empty() {
            let mut decisions = Decisions::default();
            crate::app::ops::happenings::told(happenings, &mut decisions);
            self.send(decisions);
        }
    }

    /// Every entity of `kind`, by id.
    #[cfg(test)]
    pub(crate) fn entities_of(&self, kind: Kind) -> Vec<EntityId> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby
            .entities
            .all()
            .filter(|entity| entity.kind == kind)
            .map(|entity| entity.id)
            .collect()
    }

    /// Change what the server decided of ped `id`.
    pub(crate) fn set_ped(
        &self,
        id: EntityId,
        edit: impl FnOnce(&mut PedDetail),
    ) -> Result<(), Refusal> {
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        if lobby.entities.get(id).map(|e| e.kind) != Some(Kind::Ped) {
            return Err(Refusal::Unknown);
        }
        lobby.entities.set_detail(id, |detail| {
            if let Detail::Ped(ped) = detail {
                edit(ped);
            }
        })
    }

    /// Give ped `id` a task: its simulating game starts it. Getting into a vehicle takes the
    /// seat now (refused when someone has it); getting out gives it up.
    pub(crate) fn give_task(&self, id: EntityId, task: Task) -> Result<(), Refusal> {
        if !task.valid() {
            return Err(Refusal::State);
        }
        let mut happenings = Vec::new();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            if lobby.entities.get(id).map(|e| e.kind) != Some(Kind::Ped) {
                return Err(Refusal::Unknown);
            }
            match &task {
                Task::EnterVehicle { vehicle, seat } => {
                    let before = lobby.entities.seat_of(holder(id));
                    let now = Instant::now();
                    lobby.entities.sit_ped(id, *vehicle, *seat, now)?;
                    if let Some((from, from_seat)) =
                        before.filter(|before| *before != (*vehicle, *seat))
                    {
                        happenings.push(Happening::Left {
                            player: holder(id),
                            entity: from,
                            seat: from_seat,
                        });
                    }
                }
                Task::LeaveVehicle { vehicle } => {
                    if lobby
                        .entities
                        .seat_of(holder(id))
                        .is_some_and(|(inside, _)| inside == *vehicle)
                        && let Some((entity, seat)) = lobby.entities.leave(holder(id))
                    {
                        happenings.push(Happening::Left {
                            player: holder(id),
                            entity,
                            seat,
                        });
                    }
                }
                Task::Combat { target } | Task::Follow { target, .. }
                    if *target == u64::from(id.get()) =>
                {
                    return Err(Refusal::State);
                }
                // Whom it fights or follows is in its routing bucket.
                Task::Combat { target } | Task::Follow { target, .. }
                    if lobby.entities.bucket_of(PlayerId::new(*target))
                        != lobby.entities.get(id).map_or(0, |e| e.bucket) =>
                {
                    return Err(Refusal::Bucket);
                }
                _ => {}
            }
            lobby.entities.set_detail(id, |detail| {
                if let Detail::Ped(ped) = detail {
                    ped.task = task;
                    ped.task_number = ped.task_number.wrapping_add(1);
                    ped.flags &= !ped_flag::TASK_ENDED;
                }
            })?;
        }
        if !happenings.is_empty() {
            let mut decisions = Decisions::default();
            crate::app::ops::happenings::told(happenings, &mut decisions);
            self.send(decisions);
        }
        Ok(())
    }

    /// `ped:PutInVehicle`: in the seat at once (whoever had it is refused, as with
    /// a task), and standing there.
    pub(crate) fn put_ped_in_vehicle(
        &self,
        id: EntityId,
        vehicle: EntityId,
        seat: i8,
    ) -> Result<(), Refusal> {
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            lobby.entities.sit_ped(id, vehicle, seat, Instant::now())?;
        }
        self.give_task(id, Task::Stand)
    }

    /// Set ped `id`'s health (the game's units, at most its maximum): the server's word, which
    /// its simulating game takes up. At 0 it dies (nobody's kill); above 0 a dead ped lives
    /// again.
    pub(crate) fn set_ped_health(&self, id: EntityId, health: f32) -> Result<(), Refusal> {
        if !health.is_finite() {
            return Err(Refusal::State);
        }
        let died = {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let entity = lobby
                .entities
                .get(id)
                .filter(|entity| entity.kind == Kind::Ped)
                .ok_or(Refusal::Unknown)?;
            let (_, max) = entity.health();
            let was = entity.dead();
            let health = health.clamp(0.0, max);
            lobby.entities.change(id, |body| {
                body.engine = health;
                if health <= 0.0 {
                    body.flags |= ped::DEAD;
                } else {
                    body.flags &= !ped::DEAD;
                }
            })?;
            health <= 0.0 && !was
        };
        if died {
            let mut decisions = Decisions::default();
            decisions.resources.extend(died_event(id, None, 0, 0));
            self.send(decisions);
        }
        Ok(())
    }

    /// Set ped `id`'s armour (0 to 1000): taken up by its simulating game.
    pub(crate) fn set_ped_armour(&self, id: EntityId, armour: f32) -> Result<(), Refusal> {
        if !armour.is_finite() {
            return Err(Refusal::State);
        }
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        if lobby.entities.get(id).map(|e| e.kind) != Some(Kind::Ped) {
            return Err(Refusal::Unknown);
        }
        lobby
            .entities
            .change(id, |body| body.body = armour.clamp(0.0, ped::MAX_HEALTH))
    }

    /// `ped.task` from `member`'s game: the task numbered `number` of ped `entity` ended there.
    /// Taken from the ped's simulating game only, for its current task.
    pub(crate) fn task_ended(
        &self,
        member: &Requester,
        entity: u32,
        number: u16,
    ) -> Result<(), Error> {
        let id = EntityId::new(u64::from(entity)).ok_or(Error::BadFrame)?;
        let told = {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let held = lobby
                .seats
                .get(&member.id)
                .is_some_and(|seat| seat.connection == member.connection);
            if !held {
                return Err(Error::Key);
            }
            let current = lobby.entities.get(id).and_then(|entity| {
                let ped = entity.ped()?;
                (entity.simulator == Some(member.id)
                    && ped.task_number == number
                    && ped.flags & ped_flag::TASK_ENDED == 0)
                    .then(|| ped.task.name())
            });
            match current {
                Some(name) => {
                    let _ = lobby.entities.set_detail(id, |detail| {
                        if let Detail::Ped(ped) = detail {
                            ped.flags |= ped_flag::TASK_ENDED;
                        }
                    });
                    Event::new(
                        TASK_ENDED,
                        vec![json!({"ped": id.get(), "task": name, "number": number})],
                    )
                    .ok()
                }
                None => None,
            }
        };
        if let Some(event) = told {
            let mut decisions = Decisions::default();
            decisions.resources.push((0, event));
            self.send(decisions);
        }
        Ok(())
    }

    // Relationship groups.

    /// `AddRelationshipGroup`: the group's hash (the game's hash of its name).
    pub(crate) fn add_group(&self, name: &str) -> Result<u32, Refusal> {
        if name.is_empty()
            || name.len() > MAX_GROUP_NAME
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(Refusal::State);
        }
        let hash = romevi_session::natives::joaat(name);
        let changed = {
            let mut relations = self.relations.lock().unwrap_or_else(|e| e.into_inner());
            if relations.groups.contains_key(&hash) {
                false
            } else if relations.groups.len() >= MAX_GROUPS {
                return Err(Refusal::Limit);
            } else {
                relations.groups.insert(hash, name.to_owned());
                true
            }
        };
        if changed {
            self.relations_changed();
        }
        Ok(hash)
    }

    /// Set how `group` feels about `other` (0 to 5, or 255), or clear it (`None`).
    pub(crate) fn set_relationship(
        &self,
        relation: Option<u8>,
        group: u32,
        other: u32,
    ) -> Result<(), Refusal> {
        if relation.is_some_and(|r| r > 5 && r != 255) {
            return Err(Refusal::State);
        }
        let changed = {
            let mut relations = self.relations.lock().unwrap_or_else(|e| e.into_inner());
            match relation {
                Some(relation) => {
                    if relations.pairs.len() >= MAX_RELATIONS
                        && !relations.pairs.contains_key(&(group, other))
                    {
                        return Err(Refusal::Limit);
                    }
                    relations.pairs.insert((group, other), relation) != Some(relation)
                }
                None => relations.pairs.remove(&(group, other)).is_some(),
            }
        };
        if changed {
            self.relations_changed();
        }
        Ok(())
    }

    /// How `group` feels about `other`, as resources set it.
    pub(crate) fn relationship(&self, group: u32, other: u32) -> Option<u8> {
        self.relations
            .lock()
            .ok()?
            .pairs
            .get(&(group, other))
            .copied()
    }

    /// The table as games get it, if anything is set.
    pub(crate) fn relations_event(&self) -> Option<Event> {
        self.relations.lock().ok()?.event()
    }

    /// The table changed: every game with a push stream gets it.
    fn relations_changed(&self) {
        let Some(event) = self.relations_event() else {
            return;
        };
        let players: Vec<PlayerId> = self
            .streams
            .lock()
            .map(|streams| streams.keys().copied().collect())
            .unwrap_or_default();
        let mut decisions = Decisions::default();
        decisions.order(players, &event);
        self.send(decisions);
    }
}

#[cfg(test)]
mod tests;
