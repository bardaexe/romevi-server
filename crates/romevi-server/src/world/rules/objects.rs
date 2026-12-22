// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Objects that resources create (`crate::world::objects` names the pickups' events): props,
//! doors and pickups made, locked and taken.
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::{Body, Detail, EntityId, Kind, ObjectDetail, Role, object_flag};
use romevi_session::held_door;
use romevi_session::resource::Event;
use serde_json::json;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::{self, Refusal};
use crate::world::objects::{COLLECTED, MAX_RESPAWN, PICKUP_REACH, answer};
use crate::world::rules::peds::ResourceLimits;

impl<L> World<L> {
    /// Whether `player`, at `at`, may take pickup `entity` now.
    pub(crate) fn may_take(
        &self,
        player: PlayerId,
        entity: EntityId,
        at: Option<[f32; 3]>,
    ) -> Result<(), Refusal> {
        let pickup = self
            .entities
            .get(entity)
            .filter(|e| e.object().is_some_and(|o| o.role == Role::Pickup))
            // A pickup of another routing bucket is not in this player's world.
            .filter(|e| e.bucket == self.entities.routing.bucket_of(player))
            .ok_or(Refusal::Unknown)?;
        if pickup
            .object()
            .is_some_and(|o| o.flags & object_flag::HIDDEN != 0)
        {
            return Err(Refusal::Taken);
        }
        if self
            .seats
            .get(&player)
            .is_none_or(|seat| seat.standing.dead())
        {
            return Err(Refusal::Absent);
        }
        let at = at.ok_or(Refusal::Absent)?;
        if entities::distance(at, pickup.position()) > PICKUP_REACH {
            return Err(Refusal::TooFar);
        }
        Ok(())
    }

    /// `player` has pickup `entity`: hidden for everyone until it comes back.
    pub(crate) fn taken(
        &mut self,
        player: PlayerId,
        entity: EntityId,
        now: Instant,
        decisions: &mut Decisions,
    ) {
        let Some(pickup) = self.entities.get_mut(entity) else {
            return;
        };
        let model = pickup.model;
        pickup.pickup.taken = Some(now);
        if let Detail::Object(object) = &mut pickup.detail {
            object.flags |= object_flag::HIDDEN;
        }
        info!(
            "pickup",
            "{} took pickup {entity} · #{}",
            self.name(player),
            player.get()
        );
        decisions.order([player], &answer(entity, None));
        if let Ok(event) = Event::new(
            COLLECTED,
            vec![json!({"pickup": entity.get(), "model": model as i64})],
        ) {
            decisions.resources.push((player.get(), event));
        }
    }

    /// `CreateObject` and the like: an object for `role` at `at`, made by `resource` within its
    /// `limits`. A pickup comes back `respawn` after it is taken (none: it leaves the world).
    pub(crate) fn create_object(
        &mut self,
        resource: &str,
        (model, at, heading): (u64, [f32; 3], f32),
        (detail, respawn): (ObjectDetail, Option<Duration>),
        limits: ResourceLimits,
    ) -> Result<(EntityId, Decisions), Refusal> {
        if detail.flags & !object_flag::KNOWN != 0
            || respawn.is_some_and(|after| after > MAX_RESPAWN)
        {
            return Err(Refusal::State);
        }
        let made = self.create_for(
            resource,
            (Kind::Object, model),
            &Body::at(at, heading),
            Detail::Object(detail),
            limits,
        )?;
        if detail.role == Role::Pickup
            && let Some(entity) = self.entities.get_mut(made.0)
        {
            entity.pickup.respawn = respawn;
        }
        Ok(made)
    }

    /// `Door.Add`: door `hash` is the map's door of `model` near `at`, unlocked, added by
    /// `resource`. A hash that names a door of the same resource names this one now; another
    /// resource's is refused (`Taken`).
    pub(crate) fn add_door(
        &mut self,
        resource: &str,
        (hash, model, at): (u32, u64, [f32; 3]),
        limits: ResourceLimits,
    ) -> Result<(EntityId, Decisions), Refusal> {
        if hash == 0 {
            return Err(Refusal::State);
        }
        let before = self.entities.door(hash).map(|id| {
            let owner = self.entities.get(id).and_then(|e| e.resource());
            (id, owner == Some(resource))
        });
        let mut decisions = Decisions::default();
        match before {
            Some((_, false)) => return Err(Refusal::Taken),
            Some((id, true)) => {
                decisions.extend(self.delete_entity(id).unwrap_or_default());
            }
            None => {}
        }
        let detail = ObjectDetail {
            door: hash,
            ..ObjectDetail::new(Role::Door, object_flag::FROZEN)
        };
        let (id, made) = self.create_object(resource, (model, at, 0.0), (detail, None), limits)?;
        decisions.extend(made);
        Ok((id, decisions))
    }

    /// `RemoveDoorFromSystem`: what was decided, none when there was no such door.
    pub(crate) fn remove_door(&mut self, hash: u32) -> Option<Decisions> {
        let id = self.entities.door(hash)?;
        self.delete_entity(id)
    }

    /// Whether door `hash` is locked; none when the door system has no such door.
    pub(crate) fn door_locked(&self, hash: u32) -> Option<bool> {
        let id = self.entities.door(hash)?;
        let object = self.entities.get(id)?.object()?;
        Some(object.flags & object_flag::LOCKED != 0)
    }

    /// `DoorSystemSetDoorState`: lock or unlock door `hash`.
    pub(crate) fn lock_door(&mut self, hash: u32, locked: bool) -> Result<(), Refusal> {
        let id = self.entities.door(hash).ok_or(Refusal::Unknown)?;
        self.set_object_flag(id, Some(Role::Door), object_flag::LOCKED, locked)
    }

    /// `door:SetOpen`: hold door `hash` `open` percent open, there after `lasts` (none: as the game
    /// moves it); no `open`: opening it is each game's own again.
    pub(crate) fn hold_door(
        &mut self,
        hash: u32,
        (open, lasts): (Option<i8>, Option<Duration>),
        now: Instant,
    ) -> Result<(), Refusal> {
        let longest = Duration::from_millis(u64::from(held_door::LONGEST_MS));
        if open.is_some_and(|open| !(-held_door::WIDE..=held_door::WIDE).contains(&open))
            || lasts.is_some_and(|lasts| lasts > longest)
        {
            return Err(Refusal::State);
        }
        let id = self.entities.door(hash).ok_or(Refusal::Unknown)?;
        let door = self.entities.get_mut(id).ok_or(Refusal::Unknown)?;
        door.hold_door(open, lasts, now);
        Ok(())
    }

    /// How far open door `hash` is held, in percent, or on its way to be; none when it is not held.
    pub(crate) fn door_held(&self, hash: u32) -> Option<i8> {
        let id = self.entities.door(hash)?;
        Some(self.entities.get(id)?.object()?.held?.open)
    }

    /// Set or clear an object's flag (frozen, locked); `role` it must have, if any.
    pub(crate) fn set_object_flag(
        &mut self,
        id: EntityId,
        role: Option<Role>,
        flag: u8,
        on: bool,
    ) -> Result<(), Refusal> {
        let object = self
            .entities
            .get(id)
            .and_then(|entity| entity.object())
            .ok_or(Refusal::Unknown)?;
        if role.is_some_and(|role| role != object.role) {
            return Err(Refusal::Unknown);
        }
        self.entities.set_detail(id, |detail| {
            if let Detail::Object(object) = detail {
                if on {
                    object.flags |= flag;
                } else {
                    object.flags &= !flag;
                }
            }
        })
    }
}
