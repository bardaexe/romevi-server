// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The loading screen a resource keeps up or shows (`player.LoadingScreen:Show`), as a rule alone, beside the
//! one the way over the sky raises and lowers for itself (`super::rule`): the screen is up while either
//! wishes for it.

use std::time::{Duration, Instant};

use super::rule::{Act, Facts, PICTURE_LIMIT, SCREEN_LIMIT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Gone,
    Coming,
    Up,
    /// On its way down.
    Going,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Kept {
    stage: Stage,
    since: Option<Instant>,
}

impl Kept {
    pub(super) const fn new() -> Self {
        Self {
            stage: Stage::Gone,
            since: None,
        }
    }

    /// Whether it wishes for the screen now.
    pub(super) fn holds(&self) -> bool {
        matches!(self.stage, Stage::Coming | Stage::Up)
    }

    pub(super) fn is_up(&self) -> bool {
        self.stage == Stage::Up
    }

    pub(super) fn is_idle(&self) -> bool {
        self.stage == Stage::Gone
    }

    fn enter(&mut self, stage: Stage, now: Instant) {
        (self.stage, self.since) = (stage, Some(now));
    }

    /// One frame at `now`: a resource wishes for the screen (`wanted`), the way over the sky has it up
    /// for itself (`automatic`).
    pub(super) fn step(
        &mut self,
        (wanted, automatic): (bool, bool),
        facts: &Facts,
        now: Instant,
    ) -> Option<Act> {
        let waited = self
            .since
            .map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
        match self.stage {
            Stage::Gone | Stage::Going if wanted => {
                self.enter(Stage::Coming, now);
                Some(Act::Raise)
            }
            Stage::Coming | Stage::Up if !wanted => {
                let mine = !automatic;
                self.enter(if mine { Stage::Going } else { Stage::Gone }, now);
                Some(if mine { Act::Lower } else { Act::Show })
            }
            Stage::Coming if facts.black && facts.loading => {
                self.enter(Stage::Up, now);
                None
            }
            Stage::Coming if waited >= SCREEN_LIMIT => {
                self.enter(Stage::Up, now);
                Some(Act::Plain)
            }
            Stage::Going if facts.picture || waited >= PICTURE_LIMIT => {
                self.enter(Stage::Gone, now);
                Some(Act::Show)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICTURE: Facts = Facts {
        camera: false,
        waits: false,
        ready: false,
        loading: false,
        black: false,
        picture: true,
    };
    const LOADING: Facts = Facts {
        loading: true,
        black: true,
        picture: false,
        ..PICTURE
    };

    #[test]
    fn it_comes_stays_and_goes_as_a_resource_wishes() {
        let start = Instant::now();
        let mut kept = Kept::new();
        assert_eq!(kept.step((false, false), &PICTURE, start), None);
        assert_eq!(kept.step((true, false), &PICTURE, start), Some(Act::Raise));
        assert!(kept.holds() && !kept.is_up());
        assert_eq!(kept.step((true, false), &LOADING, start), None);
        assert!(kept.is_up());
        assert_eq!(kept.step((false, false), &LOADING, start), Some(Act::Lower));
        assert_eq!(kept.step((false, false), &LOADING, start), None);
        assert_eq!(kept.step((false, false), &PICTURE, start), Some(Act::Show));
        assert!(kept.is_idle());
    }

    #[test]
    fn the_join_s_own_screen_is_not_taken_down_with_it() {
        let start = Instant::now();
        let mut kept = Kept::new();
        kept.step((true, true), &LOADING, start);
        kept.step((true, true), &LOADING, start);
        assert_eq!(kept.step((false, true), &LOADING, start), Some(Act::Show));
        assert!(kept.is_idle());
    }

    #[test]
    fn one_that_does_not_come_is_stood_in_for() {
        let start = Instant::now();
        let mut kept = Kept::new();
        kept.step((true, false), &PICTURE, start);
        let late = start + SCREEN_LIMIT;
        assert_eq!(kept.step((true, false), &PICTURE, late), Some(Act::Plain));
        assert!(kept.is_up());
    }
}
