// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The skies resources hold for one player (`player:SetSkyHold`; `crate::world::routing` keeps
//! them): a change of what a player sees sends their game its world again, and nobody else's.
//! A hold changes no bucket's sky, so it needs no leave of the owner's, in bucket 0 too.
use romevi_session::PlayerId;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::routing::{Held, HoldRefused};

impl<L> World<L> {
    /// `player:SetSkyHold`: `resource`'s hold of `player`'s sky, or none to let go of it.
    /// Refused for a player who is not here, and past the most holds a player has.
    pub(crate) fn set_sky_hold(
        &mut self,
        player: PlayerId,
        resource: &str,
        held: Option<Held>,
    ) -> Result<Decisions, HoldRefused> {
        if !self.players.contains_key(&player) {
            return Err(HoldRefused::Gone);
        }
        let holds = self.entities.routing.holds_mut();
        let mut decisions = Decisions::default();
        if holds.set(player, resource, held)? {
            decisions.worlds.push(player);
        }
        Ok(decisions)
    }

    /// `player:GetSkyHold`: `resource`'s own hold of `player`'s sky.
    pub(crate) fn sky_hold(&self, player: PlayerId, resource: &str) -> Option<Held> {
        self.entities.routing.holds().of(player, resource)
    }

    /// Resource `name` stopped: its holds go, and the players whose sky that changed are sent
    /// their world again.
    pub(crate) fn sky_holds_stopped(&mut self, name: &str, decisions: &mut Decisions) {
        let changed = self.entities.routing.holds_mut().stopped(name);
        decisions.worlds.extend(changed);
    }
}
