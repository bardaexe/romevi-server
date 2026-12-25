// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The maintenance: players who left, resources that stopped, loops whose entity is gone, and
//! which game runs which loop as players move.

use std::collections::BTreeSet;
use std::time::Instant;

use romevi_session::PlayerId;

use super::registry::Particles;
use super::{MAINTAIN_EVERY, View};

impl Particles {
    /// `resource` stopped: its loops fade out in every game that runs them.
    pub(crate) fn stopped(&mut self, resource: &str) {
        let ids: BTreeSet<u32> = self.loops_of(resource).into_iter().collect();
        if ids.is_empty() {
            return;
        }
        self.loops.retain(|id, _| !ids.contains(id));
        self.forget(&ids, false);
    }

    /// Every [`MAINTAIN_EVERY`]: the games of players who left are given nothing more, the loops
    /// whose entity is gone stop, and each game is given the loops its player came near and
    /// drops those they left.
    pub(crate) fn maintain(&mut self, view: &dyn View, now: Instant) {
        if self
            .maintained
            .is_some_and(|at| now.saturating_duration_since(at) < MAINTAIN_EVERY)
        {
            return;
        }
        self.maintained = Some(now);
        let present: BTreeSet<PlayerId> = view.players().into_iter().collect();
        self.shown.retain(|player, _| present.contains(player));
        let gone: BTreeSet<u32> = self
            .loops
            .iter()
            .filter(|(_, found)| found.new.whereabouts(view).is_none())
            .map(|(id, _)| *id)
            .collect();
        if !gone.is_empty() {
            self.loops.retain(|id, _| !gone.contains(id));
            self.forget(&gone, true);
        }
        let players: Vec<PlayerId> = self.shown.keys().copied().collect();
        for player in players {
            self.bring(view, player);
        }
    }
}
