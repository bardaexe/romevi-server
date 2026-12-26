// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The screens' rules: a report taken or not, a screen closed by its game or its silence, by the
//! player going away, dying or leaving, or by its resource stopping, and a transfer refused while
//! one is open.

use std::time::Instant;

use super::{
    Facts, Fired, Open, SAME_PLACE, SCREEN_CLAIM_RANGE, SCREEN_LEFT_RANGE, SCREEN_UNHEARD, Screen,
    Screens, Stand, Used,
};

/// The metres between two places.
fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

/// Whether `a` and `b` are one screen: the page's resource, the model, and the same place.
fn same(a: &Screen, b: &Screen) -> bool {
    a.resource == b.resource && a.model == b.model && distance(a.position, b.position) <= SAME_PLACE
}

/// Whether a living player stands within reach of `screen` (never for a place that is no number).
fn may_open(screen: &Screen, facts: Facts) -> bool {
    let near = |at| distance(screen.position, at) <= SCREEN_CLAIM_RANGE;
    facts.has_pages && !facts.player.dead && facts.player.at.is_some_and(near)
}

/// Whether the server has a player where they can no longer use `screen`.
fn gone(screen: &Screen, player: Stand) -> bool {
    let far = |at| distance(screen.position, at) > SCREEN_LEFT_RANGE;
    player.dead || player.at.is_some_and(far)
}

impl Screens {
    /// What `player`'s game said at `now`, checked by `facts`. Whether it was taken. The open
    /// screen said again goes on; another one said open ends it, as a game has one at a time.
    pub(crate) fn used(&mut self, player: u64, used: Used, facts: Facts, now: Instant) -> bool {
        let known = self
            .open
            .get_mut(&player)
            .filter(|open| same(&open.screen, &used.screen));
        if !used.on {
            let known = known.is_some();
            if known {
                self.close(player);
            }
            return known;
        }
        if let Some(open) = known {
            open.heard = now;
            return true;
        }
        self.close(player);
        if !may_open(&used.screen, facts) {
            return false;
        }
        let open = Open {
            screen: used.screen.clone(),
            heard: now,
        };
        self.open.insert(player, open);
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

    /// `player` left, or their game connected anew: their screen closes.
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

    /// The screens whose game went silent before `now` close, and those whose player, as `stand`
    /// has them, died or went away.
    pub(crate) fn check(&mut self, now: Instant, stand: impl Fn(u64) -> Stand) {
        let over = |(player, open): (&u64, &Open)| {
            let silent = now.saturating_duration_since(open.heard) >= SCREEN_UNHEARD;
            (silent || gone(&open.screen, stand(*player))).then_some(*player)
        };
        let players: Vec<u64> = self.open.iter().filter_map(over).collect();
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
