// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own interactions, menus, dialogs and notices: the registry refreshed with the
//! players, and what it says sent to their games.

use super::Host;
use crate::resources::api::player;
use std::time::Instant;

impl Host {
    /// A game's UI report, checked by the registry against the world as it is now.
    /// The players as the UI registry sees them, read again: where they are, alive, spawned,
    /// their bucket.
    pub(in crate::resources) fn ui_refresh(&mut self) {
        let shared = self.world.as_ref().and_then(std::sync::Weak::upgrade);
        let mut state = crate::resources::gameui::lock(&self.ui);
        let book = &self.book;
        crate::resources::gameui::refresh(
            &mut state,
            &self.players,
            |id| player::is_spawned(book, id),
            shared.as_deref(),
        );
    }

    pub(super) fn ui_report(
        &mut self,
        report: impl FnOnce(
            &mut crate::world::gameui::Registry,
            &crate::resources::gameui::Live,
            Instant,
        ),
    ) {
        self.ui_refresh();
        let shared = self.world.as_ref().and_then(std::sync::Weak::upgrade);
        let mut state = crate::resources::gameui::lock(&self.ui);
        let crate::resources::gameui::UiState { registry, players } = &mut *state;
        let live = crate::resources::gameui::Live {
            players,
            world: shared,
        };
        report(registry, &live, Instant::now());
    }

    /// What the UI registry wants sent, sent; what resources should hear, fired.
    pub(super) fn ui_outgoing(&mut self) {
        let (out, fired) = {
            let mut state = crate::resources::gameui::lock(&self.ui);
            (state.registry.take_out(), state.registry.take_fired())
        };
        for (player, packet) in out {
            if let Ok(target) = i64::try_from(player) {
                self.send(target, &packet);
            }
        }
        for fired in fired {
            let (hook, args) = fired.hook();
            self.runtime.fire(hook, &args);
        }
    }

    /// The UI registry's maintain step (`crate::world::gameui::Registry::maintain`), at most every
    /// [`crate::world::gameui::MAINTAIN_EVERY`]: the players as it sees them are read again first.
    pub fn ui_maintain(&mut self, now: Instant) {
        if self.ui_maintained.is_some_and(|at| {
            now.saturating_duration_since(at) < crate::world::gameui::MAINTAIN_EVERY
        }) {
            return;
        }
        self.ui_maintained = Some(now);
        self.ui_refresh();
        let shared = self.world.as_ref().and_then(std::sync::Weak::upgrade);
        let (refused, dropped) = {
            let mut state = crate::resources::gameui::lock(&self.ui);
            let crate::resources::gameui::UiState { registry, players } = &mut *state;
            let live = crate::resources::gameui::Live {
                players,
                world: shared,
            };
            registry.maintain(&live, now);
            (registry.take_refused(), registry.pause.take_dropped(now))
        };
        if dropped > 0 {
            debug!(
                "resource",
                "pause_reports_dropped: {dropped} report(s) of pause menu pages came faster than a player presses and did not count"
            );
        }
        if refused > 0 {
            debug!(
                "resource",
                "interaction_refused: {refused} use(s) of interactions did not count (too far, too soon, not shown to the player, or gone)"
            );
        }
    }
}
