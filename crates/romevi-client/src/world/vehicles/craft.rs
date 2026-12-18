// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What kind of craft a copy is (on wheels, on water, in the air), and what a boat's or an
//! aircraft's copy needs besides its push: a boat is anchored while its driver's rests and let go
//! (again and again: the game anchors a boat nobody here steers) while it moves; a running
//! aircraft keeps its blades at speed. Pure; the game side is [`super::follow`].

use std::time::{Duration, Instant};

/// What moves a copy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Craft {
    #[default]
    Wheels,
    /// Boats and jet skis.
    Boat,
    /// Helicopters and planes.
    Air,
}

impl Craft {
    /// The kind of a model the game says is a helicopter, a plane, a boat or a jet ski.
    pub(super) fn of(heli: bool, plane: bool, boat: bool, jet_ski: bool) -> Self {
        if heli || plane {
            Self::Air
        } else if boat || jet_ski {
            Self::Boat
        } else {
            Self::Wheels
        }
    }
}

/// A moving boat's anchor is let go again this often: the game drops it on a boat nobody here
/// steers, and then a written velocity reads back nothing.
pub(super) const LET_GO_EVERY: Duration = Duration::from_millis(500);
/// A running aircraft's blades are set to full speed again this often: its pilot here gives no
/// throttle, so they would wind down.
pub(super) const BLADES_EVERY: Duration = Duration::from_secs(1);

/// A boat's or an aircraft's copy: what was last done to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Kept {
    /// Anchored (true) or let go (false) when; none before the first.
    anchor: Option<(bool, Instant)>,
    /// When its blades were last set to full speed.
    blades_at: Option<Instant>,
}

impl Kept {
    /// A boat at `now`, its driver's `at_rest` or not: anchor it (true), let it go (false), or
    /// leave it.
    pub(super) fn anchor(&mut self, at_rest: bool, now: Instant) -> Option<bool> {
        let due = match self.anchor {
            None => true,
            Some((anchored, _)) if anchored != at_rest => true,
            Some((false, at)) => now.saturating_duration_since(at) >= LET_GO_EVERY,
            Some((true, _)) => false,
        };
        due.then(|| {
            self.anchor = Some((at_rest, now));
            at_rest
        })
    }

    /// Whether the boat's anchor was never decided yet (the game is then told to leave it to us
    /// however far from the camera it is).
    pub(super) fn first_anchor(&self) -> bool {
        self.anchor.is_none()
    }

    /// An aircraft whose engine `runs` at `now`: whether its blades are set to full speed now.
    pub(super) fn blades(&mut self, runs: bool, now: Instant) -> bool {
        if !runs {
            self.blades_at = None;
            return false;
        }
        let due = self
            .blades_at
            .is_none_or(|at| now.saturating_duration_since(at) >= BLADES_EVERY);
        if due {
            self.blades_at = Some(now);
        }
        due
    }
}
