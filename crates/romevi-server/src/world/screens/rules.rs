// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The screens' rules: a report taken or not, a screen closed by its game, by the player
//! leaving, by its resource stopping or by time, and a transfer refused while one is open.

use std::time::Instant;

use super::{Facts, Fired, Open, SCREEN_CLAIM_RANGE, SCREEN_USE_LONGEST, Screen, Screens, Used};

/// Whether `screen` is within reach of the player `at`.
fn within_reach(screen: &Screen, at: Option<[f32; 3]>) -> bool {
    let Some(at) = at else {
        return false;
    };
    let squared: f32 = (0..3).map(|i| (screen.position[i] - at[i]).powi(2)).sum();
    screen.position.iter().all(|value| value.is_finite()) && squared.sqrt() <= SCREEN_CLAIM_RANGE
}

impl Screens {
    /// What `player`'s game said at `now`, checked by `facts`. Whether it was taken.
    pub(crate) fn used(&mut self, player: u64, used: Used, facts: Facts, now: Instant) -> bool {
        if !used.on {
            let same = self.open.get(&player).is_some_and(|open| {
                open.screen.resource == used.screen.resource
                    && open.screen.model == used.screen.model
            });
            if same {
                self.close(player);
            }
            return same;
        }
        if self.open.contains_key(&player)
            || !facts.has_pages
            || !within_reach(&used.screen, facts.at)
        {
            return false;
        }
        self.open.insert(
            player,
            Open {
                screen: used.screen.clone(),
                since: now,
            },
        );
        self.fired.push(Fired::Opened {
            player,
            screen: used.screen,
        });
        true
    }

    /// `player`'s screen closed, heard.
    fn close(&mut self, player: u64) {
        self.noted.remove(&player);
        if let Some(open) = self.open.remove(&player) {
            self.fired.push(Fired::Closed {
                player,
                screen: open.screen,
            });
        }
    }

    /// `player` left: their screen closes.
    pub(crate) fn left(&mut self, player: u64) {
        self.close(player);
    }

    /// Resource `name` stopped: the screens with its page close.
    pub(crate) fn stopped(&mut self, name: &str) {
        let players: Vec<u64> = self
            .open
            .iter()
            .filter(|(_, open)| open.screen.resource == name)
            .map(|(player, _)| *player)
            .collect();
        for player in players {
            self.close(player);
        }
    }

    /// The screens open longer than [`SCREEN_USE_LONGEST`] at `now` close.
    pub(crate) fn expire(&mut self, now: Instant) {
        let players: Vec<u64> = self
            .open
            .iter()
            .filter(|(_, open)| now.saturating_duration_since(open.since) >= SCREEN_USE_LONGEST)
            .map(|(player, _)| *player)
            .collect();
        for player in players {
            self.close(player);
        }
    }

    /// The screen `player` has open.
    pub(crate) fn open(&self, player: u64) -> Option<&Screen> {
        self.open.get(&player).map(|open| &open.screen)
    }

    /// Whether a transfer `player`'s game made by itself is refused now: their screen is open.
    /// The second answer is whether it is the first refused this visit (to log it once).
    pub(crate) fn refuses_transfer(&mut self, player: u64) -> (bool, bool) {
        if !self.open.contains_key(&player) {
            return (false, false);
        }
        (true, self.noted.insert(player))
    }

    /// What resources are to hear, oldest first.
    pub(crate) fn take_fired(&mut self) -> Vec<Fired> {
        std::mem::take(&mut self.fired)
    }
}
