// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Leaving a server for single player by a restart: the cover goes up, the launcher hears of it,
//! and it closes the game and starts it again without a server. Nothing else is done here: the
//! session goes on under the cover until the game ends, so its lease is given back as on any end.

use std::time::{Duration, Instant};

use crate::platform::launcher::{LeaveTo, SwitchWay};

use super::machine::Stage;
use super::poll;

/// How long the screen may take to go black before the launcher is told all the same.
const COVER_LIMIT: Duration = Duration::from_secs(5);

/// The answer to an order this build cannot carry out, in words for the player.
const NOT_IN_PLACE: &str = "The game has to restart to go back to single player.";

/// A way back to single player that is under way.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Leaving {
    id: u64,
    began: Instant,
    told: bool,
}

/// What this frame does for it.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Step {
    Wait,
    /// The launcher hears that the cover is up, for this order.
    TellCovered(u64),
    /// The launcher did not end the game: it closes on its own.
    Close,
}

impl Step {
    /// Carry it out, with the switch's lock let go.
    pub(super) fn carry_out(self) {
        match self {
            Step::Wait => {}
            Step::TellCovered(id) => {
                if let Some(told) = Stage::Cover.told() {
                    poll::tell(id, told, None);
                }
            }
            Step::Close => crate::platform::fatal::offline(
                "The game could not be restarted into single player. Start it again from ROME VI.",
            ),
        }
    }
}

/// The order taken at `now`, or what the launcher and the player are told instead.
pub(super) fn accept(to: &LeaveTo, now: Instant) -> Result<Leaving, &'static str> {
    match to.way {
        SwitchWay::Restart => Ok(Leaving {
            id: to.id,
            began: now,
            told: false,
        }),
        SwitchWay::InPlace => Err(NOT_IN_PLACE),
    }
}

impl Leaving {
    /// One frame at `now`: `faded` once the screen is black, `gone` when the launcher stopped
    /// answering.
    pub(super) fn step(&mut self, faded: bool, gone: bool, now: Instant) -> Step {
        let waited = now.saturating_duration_since(self.began);
        if gone || waited >= super::RESTART_WAIT {
            return Step::Close;
        }
        if !self.told && (faded || waited >= COVER_LIMIT) {
            self.told = true;
            return Step::TellCovered(self.id);
        }
        Step::Wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(way: SwitchWay) -> LeaveTo {
        LeaveTo { id: 7, way }
    }

    #[test]
    fn the_launcher_hears_once_that_the_cover_is_up() {
        let start = Instant::now();
        let mut leaving = accept(&order(SwitchWay::Restart), start).unwrap();
        assert_eq!(leaving.step(false, false, start), Step::Wait);
        assert_eq!(leaving.step(true, false, start), Step::TellCovered(7));
        assert_eq!(leaving.step(true, false, start), Step::Wait);
    }

    #[test]
    fn a_fade_that_never_ends_does_not_keep_the_player() {
        let start = Instant::now();
        let mut leaving = accept(&order(SwitchWay::Restart), start).unwrap();
        assert_eq!(
            leaving.step(false, false, start + COVER_LIMIT),
            Step::TellCovered(7)
        );
    }

    #[test]
    fn the_game_closes_when_the_launcher_does_not_restart_it() {
        let start = Instant::now();
        let mut leaving = accept(&order(SwitchWay::Restart), start).unwrap();
        assert_eq!(
            leaving.step(true, false, start + super::super::RESTART_WAIT),
            Step::Close
        );
        let mut leaving = accept(&order(SwitchWay::Restart), start).unwrap();
        assert_eq!(leaving.step(false, true, start), Step::Close);
    }

    #[test]
    fn an_order_to_leave_in_place_is_refused_in_words() {
        let refused = accept(&order(SwitchWay::InPlace), Instant::now());
        assert_eq!(refused, Err(NOT_IN_PLACE));
    }
}
