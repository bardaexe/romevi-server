// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The spawn hold: the resources holding a player's spawn, and the spawns that may go.
use std::collections::BTreeSet;

use super::{Asked, Looks};

impl Looks {
    /// Resource `resource` holds player `player`'s spawn (`held`) or lets go. A spawn that
    /// waited may go once nothing holds it.
    pub(crate) fn hold(&mut self, player: u64, resource: &str, held: bool) {
        if held {
            self.holds.insert((player, resource.to_owned()));
            self.released.remove(&player);
        } else if self.holds.remove(&(player, resource.to_owned())) {
            self.released.insert(player);
        }
    }

    /// Resource `resource` stopped: its holds go, and the players shown its person (whose
    /// games are to remove it: [`Looks::preview`] with none).
    pub(crate) fn stopped(&mut self, resource: &str) -> Vec<u64> {
        let players: Vec<u64> = self
            .holds
            .iter()
            .filter(|(_, by)| by == resource)
            .map(|(player, _)| *player)
            .collect();
        for player in players {
            self.hold(player, resource, false);
        }
        self.previews
            .iter()
            .filter(|(_, by)| *by == resource)
            .map(|(player, _)| *player)
            .collect()
    }

    /// Whether a resource holds player `player`'s spawn.
    pub(crate) fn held(&self, player: u64) -> bool {
        self.holds.iter().any(|(held, _)| *held == player)
    }

    /// Whether a spawn ordered for player `player` waits: a resource holds it, or their game is
    /// making their look after joining.
    pub(crate) fn spawn_waits(&self, player: u64) -> bool {
        self.held(player)
            || self
                .pending
                .values()
                .any(|pending| pending.player == player && pending.asked == Asked::Join)
    }

    /// The players whose spawn may go now (a hold or a wait ended), once each.
    pub(crate) fn take_released(&mut self) -> Vec<u64> {
        let released = std::mem::take(&mut self.released);
        released
            .into_iter()
            .filter(|player| !self.spawn_waits(*player))
            .collect()
    }

    /// The players whose held state changed since their game was last told, and whether their
    /// spawn is held now: each change once. Two resources holding tell once; a game that
    /// reconnected (or a player who left) is forgotten, so it is told again.
    pub(crate) fn take_hold_changes(&mut self) -> Vec<(u64, bool)> {
        let held: BTreeSet<u64> = self.holds.iter().map(|(player, _)| *player).collect();
        let mut changes: Vec<(u64, bool)> = held
            .difference(&self.told_held)
            .map(|player| (*player, true))
            .collect();
        changes.extend(
            self.told_held
                .difference(&held)
                .map(|player| (*player, false)),
        );
        self.told_held = held;
        changes.sort_unstable();
        changes
    }
}
