// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Objects that resources create, the hub's side (`world::objects` names the pickups' events):
//! props, doors and pickups made, locked and taken.
use std::time::{Duration, Instant};

use romevi_session::entity::{Body, Detail, EntityId, Kind, ObjectDetail, Role, object_flag};
use romevi_session::resource::Event;
use romevi_session::{Error, PlayerId};
use serde_json::json;

use crate::app::{Hub, Lobby, Requester};
use crate::world::decisions::Decisions;
use crate::world::entities::{self, Refusal};
use crate::world::objects::{COLLECTED, MAX_RESPAWN, PICKUP_REACH, answer};
use crate::world::vehicles::Pending;

/// Whether `player`, at `at`, may take pickup `entity` now.
pub(crate) fn may_take(
    lobby: &Lobby,
    player: PlayerId,
    entity: EntityId,
    at: Option<[f32; 3]>,
) -> Result<(), Refusal> {
    let pickup = lobby
        .entities
        .get(entity)
        .filter(|e| e.object().is_some_and(|o| o.role == Role::Pickup))
        // A pickup of another routing bucket is not in this player's world.
        .filter(|e| e.bucket == lobby.entities.routing.bucket_of(player))
        .ok_or(Refusal::Unknown)?;
    if pickup
        .object()
        .is_some_and(|o| o.flags & object_flag::HIDDEN != 0)
    {
        return Err(Refusal::Taken);
    }
    if lobby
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
    lobby: &mut Lobby,
    player: PlayerId,
    entity: EntityId,
    now: Instant,
    decisions: &mut Decisions,
) {
    let Some(pickup) = lobby.entities.get_mut(entity) else {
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
        lobby.name(player),
        player.get()
    );
    if let Some(answer) = answer(entity, None) {
        decisions.order([player], &answer);
    }
    if let Ok(event) = Event::new(
        COLLECTED,
        vec![json!({"pickup": entity.get(), "model": model as i64})],
    ) {
        decisions.resources.push((player.get(), event));
    }
}

impl Hub {
    /// `CreateObject` and the like: an object for `role` at `at`, made by `resource`. A
    /// pickup comes back `respawn` after it is taken (none: it leaves the world).
    pub(crate) fn create_object(
        &self,
        resource: &str,
        model: u64,
        (at, heading): ([f32; 3], f32),
        detail: ObjectDetail,
        respawn: Option<Duration>,
    ) -> Result<EntityId, Refusal> {
        if detail.flags & !object_flag::KNOWN != 0
            || respawn.is_some_and(|after| after > MAX_RESPAWN)
        {
            return Err(Refusal::State);
        }
        let id = self.create_for(
            resource,
            Kind::Object,
            model,
            &Body::at(at, heading),
            Detail::Object(detail),
        )?;
        if detail.role == Role::Pickup {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(entity) = lobby.entities.get_mut(id) {
                entity.pickup.respawn = respawn;
            }
        }
        Ok(id)
    }

    /// `Door.Add`: door `hash` is the map's door of `model` near `at`, unlocked, added by
    /// `resource`. A hash that names a door of the same resource names this one now; another
    /// resource's is refused (`Taken`).
    pub(crate) fn add_door(
        &self,
        resource: &str,
        hash: u32,
        model: u64,
        at: [f32; 3],
    ) -> Result<EntityId, Refusal> {
        if hash == 0 {
            return Err(Refusal::State);
        }
        let before = {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            lobby.entities.door(hash).map(|id| {
                let owner = lobby.entities.get(id).and_then(|e| e.resource());
                (id, owner == Some(resource))
            })
        };
        match before {
            Some((_, false)) => return Err(Refusal::Taken),
            Some((id, true)) => {
                self.delete_entity(id);
            }
            None => {}
        }
        let detail = ObjectDetail {
            door: hash,
            ..ObjectDetail::new(Role::Door, object_flag::FROZEN)
        };
        self.create_object(resource, model, (at, 0.0), detail, None)
    }

    /// `RemoveDoorFromSystem`: whether there was such a door.
    pub(crate) fn remove_door(&self, hash: u32) -> bool {
        let id = {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            lobby.entities.door(hash)
        };
        id.is_some_and(|id| self.delete_entity(id))
    }

    /// Whether door `hash` is locked; none when the door system has no such door.
    pub(crate) fn door_locked(&self, hash: u32) -> Option<bool> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let id = lobby.entities.door(hash)?;
        let object = lobby.entities.get(id)?.object()?;
        Some(object.flags & object_flag::LOCKED != 0)
    }

    /// `DoorSystemSetDoorState`: lock or unlock door `hash`.
    pub(crate) fn lock_door(&self, hash: u32, locked: bool) -> Result<(), Refusal> {
        let id = {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            lobby.entities.door(hash).ok_or(Refusal::Unknown)?
        };
        self.set_object_flag(id, Some(Role::Door), object_flag::LOCKED, locked)
    }

    /// Set or clear an object's flag (frozen, locked); `role` it must have, if any.
    pub(crate) fn set_object_flag(
        &self,
        id: EntityId,
        role: Option<Role>,
        flag: u8,
        on: bool,
    ) -> Result<(), Refusal> {
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let object = lobby
            .entities
            .get(id)
            .and_then(|entity| entity.object())
            .ok_or(Refusal::Unknown)?;
        if role.is_some_and(|role| role != object.role) {
            return Err(Refusal::Unknown);
        }
        lobby.entities.set_detail(id, |detail| {
            if let Detail::Object(object) = detail {
                if on {
                    object.flags |= flag;
                } else {
                    object.flags &= !flag;
                }
            }
        })
    }

    /// `pickup.take` from `member`'s game: checked, put to the resources, settled.
    pub(crate) fn take_pickup(&self, member: &Requester, entity: u32) -> Result<(), Error> {
        let id = EntityId::new(u64::from(entity)).ok_or(Error::BadFrame)?;
        let model = {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            lobby.entities.get(id).map_or(0, |entity| entity.model)
        };
        self.ask(Pending::Pickup {
            player: member.id,
            connection: member.connection,
            entity: id,
            model,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests;
