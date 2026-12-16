// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources read and change of an entity directly, under the world's lock (nothing to
//! decide or tell, so no `World` rule), and an entity deleted.
use romevi_session::PlayerId;
#[cfg(test)]
use romevi_session::entity::Kind;
use romevi_session::entity::{Body, EntityId};

use crate::app::Hub;
use crate::world::entities::{Entity, Orphan, Refusal};

impl Hub {
    /// Read an entity.
    pub(crate) fn with_entity<T>(
        &self,
        id: EntityId,
        read: impl FnOnce(&Entity) -> T,
    ) -> Option<T> {
        self.world(|world| world.entities.get(id).map(read))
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
        edit: impl FnOnce(&mut Body),
    ) -> Result<(), Refusal> {
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.change(id, edit)
    }

    pub(crate) fn lock_vehicle(&self, id: EntityId, locked: bool) -> Result<(), Refusal> {
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.set_locked(id, locked)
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
}
