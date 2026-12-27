// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The weapon in a player's hand (`player:GetHeldWeapon`, `Player.OnHeldWeaponChanged`): taken
//! from their last accepted pose at each sync (`crate::world::fights::held`), forgotten when they
//! are despawned (a spawn starts afresh), kept over a seat taken back.

use romevi_session::PlayerId;

use crate::world::decisions::Decisions;
use crate::world::fights::held;
use crate::world::{Moment, World};

impl<L> World<L> {
    /// At `id`'s sync: the weapon their last accepted pose holds, kept, and a change told to the
    /// resources as [`held::report`] allows. Nothing for a spectator or a player out of the
    /// world, nor for a pose that says nothing of fighting.
    pub(crate) fn settle_held(&mut self, id: PlayerId, moment: Moment) -> Decisions {
        let mut decisions = Decisions::default();
        if self.spectating(id) || !self.in_world(id, moment.requires_spawn) {
            return decisions;
        }
        let Some(combat) = self.pose(id).and_then(|pose| pose.combat()) else {
            return decisions;
        };
        let Some(seat) = self.seats.get_mut(&id) else {
            return decisions;
        };
        if let Some((weapon, previous)) = held::report(&mut seat.held, combat.weapon, moment.now)
            && let Some(event) = held::held_event(id.get(), weapon, previous)
        {
            decisions.resources.push((id.get(), event));
        }
        decisions
    }

    /// The weapon in player `id`'s hand as their game last reported it: none before the first
    /// report since their spawn, when it reported none, and while they are not here, have not
    /// loaded the current world or spectate.
    pub(crate) fn held_weapon(&self, id: PlayerId) -> Option<u32> {
        let seat = self.seats.get(&id)?;
        let here = seat.left.is_none() && seat.loaded == Some(self.world_epoch);
        if !here || self.spectating(id) {
            return None;
        }
        seat.held?.weapon()
    }
}
