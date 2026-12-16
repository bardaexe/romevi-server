// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Objects that resources create, the hub's side (`world::objects` names the pickups' events):
//! props, doors and pickups made, locked and taken.
use std::time::Duration;

use romevi_session::entity::{Body, Detail, EntityId, Kind, ObjectDetail, Role, object_flag};

use crate::app::Hub;
use crate::world::entities::Refusal;
use crate::world::objects::MAX_RESPAWN;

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
        id.is_some_and(|id| {
            self.decide(|world| world.delete_entity(id).ok_or(()))
                .is_ok()
        })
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
}

#[cfg(test)]
mod tests;
