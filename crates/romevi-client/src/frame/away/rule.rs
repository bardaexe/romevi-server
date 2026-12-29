// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the player sees while the connection to the server is lost, as a rule alone, with the clock
//! passed in.
//!
//! A short loss leaves the game to be seen, with a small line over it. From [`AWAY_AFTER`] on the
//! camera goes up over the sky and the game's loading screen is up, as on a join, with a card that says
//! what goes on. Back on the server, the line alone just goes; else the join's hold is armed, which
//! brings the camera down once the player stands in the world again.

use std::time::{Duration, Instant};

/// How long after the loss was noticed the game stays to be seen: most losses are over by then, and the
/// world stands still meanwhile.
pub(super) const AWAY_AFTER: Duration = Duration::from_secs(5);

/// What one frame knows.
#[derive(Clone, Copy, Debug)]
pub(super) struct Facts {
    /// Since when the connection is lost, if it is.
    pub(super) lost: Option<Instant>,
    /// The time to get back is over.
    pub(super) over: bool,
    /// The loading screen the game started with is up: there is nothing to be seen under it.
    pub(super) loading: bool,
    /// The server has the player again.
    pub(super) online: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    /// Nothing is wrong.
    #[default]
    Here,
    /// Lost, the game to be seen.
    Lately,
    /// Lost, under the game's first loading screen.
    Loading,
    /// Lost, or not in the world again yet, the camera over the sky.
    Above,
}

/// What is to be done in the game now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    /// The camera goes up and nobody steers the player.
    Rise,
    /// Back: the player is let go, and the camera comes down once they stand in the world.
    Return,
}

/// What the player is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tell {
    Nothing,
    /// A small line over the game.
    Line,
    /// A card, with what they can do.
    Card,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Rule(Stage);

impl Rule {
    pub(super) const fn new() -> Self {
        Self(Stage::Here)
    }

    /// One frame at `now`.
    pub(super) fn step(&mut self, facts: &Facts, now: Instant) -> (Tell, Option<Act>) {
        let Some(since) = facts.lost else {
            return self.not_lost(facts);
        };
        let long = facts.over || now.saturating_duration_since(since) >= AWAY_AFTER;
        let act = match self.0 {
            Stage::Above => None,
            _ if facts.loading => {
                self.0 = Stage::Loading;
                None
            }
            _ if long => {
                self.0 = Stage::Above;
                Some(Act::Rise)
            }
            _ => {
                self.0 = Stage::Lately;
                None
            }
        };
        let tell = match self.0 {
            Stage::Lately => Tell::Line,
            _ => Tell::Card,
        };
        (tell, act)
    }

    fn not_lost(&mut self, facts: &Facts) -> (Tell, Option<Act>) {
        // Between the loss and the seat taken again nothing is decided.
        if self.0 == Stage::Above && !facts.online {
            return (Tell::Nothing, None);
        }
        let above = std::mem::take(&mut self.0) == Stage::Above;
        (Tell::Nothing, above.then_some(Act::Return))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONLINE: Facts = Facts {
        lost: None,
        over: false,
        loading: false,
        online: true,
    };

    fn lost(since: Instant) -> Facts {
        Facts {
            lost: Some(since),
            online: false,
            ..ONLINE
        }
    }

    #[test]
    fn a_short_loss_leaves_the_game_to_be_seen() {
        let start = Instant::now();
        let mut rule = Rule::new();
        assert_eq!(rule.step(&ONLINE, start), (Tell::Nothing, None));
        for gone in [Duration::ZERO, AWAY_AFTER - Duration::from_millis(1)] {
            assert_eq!(rule.step(&lost(start), start + gone), (Tell::Line, None));
        }
        assert_eq!(
            rule.step(&ONLINE, start + AWAY_AFTER),
            (Tell::Nothing, None)
        );
    }

    #[test]
    fn a_longer_one_goes_up_once_and_comes_down_once_the_player_is_back() {
        let start = Instant::now();
        let mut rule = Rule::new();
        rule.step(&lost(start), start);
        let long = start + AWAY_AFTER;
        assert_eq!(rule.step(&lost(start), long), (Tell::Card, Some(Act::Rise)));
        assert_eq!(rule.step(&lost(start), long), (Tell::Card, None));
        // The connection is there, the seat is not yet.
        let between = Facts {
            online: false,
            ..ONLINE
        };
        assert_eq!(rule.step(&between, long), (Tell::Nothing, None));
        assert_eq!(rule.step(&ONLINE, long), (Tell::Nothing, Some(Act::Return)));
        assert_eq!(rule.step(&ONLINE, long), (Tell::Nothing, None));
        // Lost again on the way down: from the start.
        let again = long + Duration::from_secs(1);
        assert_eq!(rule.step(&lost(again), again), (Tell::Line, None));
    }

    #[test]
    fn who_gives_up_early_is_told_so_at_once() {
        let start = Instant::now();
        let over = Facts {
            over: true,
            ..lost(start)
        };
        assert_eq!(
            Rule::new().step(&over, start),
            (Tell::Card, Some(Act::Rise))
        );
    }

    #[test]
    fn under_the_first_loading_screen_there_is_only_the_card() {
        let start = Instant::now();
        let mut rule = Rule::new();
        let loading = Facts {
            loading: true,
            ..lost(start)
        };
        for gone in [Duration::ZERO, AWAY_AFTER * 3] {
            assert_eq!(rule.step(&loading, start + gone), (Tell::Card, None));
        }
        // That hold goes on by itself.
        assert_eq!(rule.step(&ONLINE, start), (Tell::Nothing, None));
    }
}
