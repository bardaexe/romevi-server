// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The items resources open or close for one player (`crate::world::features::item_rules`).
use romevi_session::PlayerId;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::features::item_rules::Refused;

impl<L> World<L> {
    /// `resource` opens `item` for `player` (`Some(true)`), leaves it to the game's own lock
    /// (`Some(false)`), or takes its rule back (`None`). Their game is told when that changed
    /// anything.
    pub(crate) fn set_unlock(
        &mut self,
        resource: &str,
        player: PlayerId,
        item: u32,
        open: Option<bool>,
    ) -> Result<Decisions, Refused> {
        if !self.seats.contains_key(&player) {
            return Err(Refused::Gone);
        }
        let mut decisions = Decisions::default();
        if self.item_rules.set(resource, player, item, open)? {
            decisions.unlocks.push(player);
        }
        Ok(decisions)
    }
}
