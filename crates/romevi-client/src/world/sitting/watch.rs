// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The local player's sit, without the game: a scenario that has run a moment and in which the
//! player has settled is a sit at the seat the game names (or where the player settled), until
//! the scenario has stopped a moment or the player is no longer at the seat.

use std::time::{Duration, Instant};

use romevi_session::sit::{REPORT_WITHIN, Sit, wrap_heading};

/// A scenario runs this long before it is a sit: one that starts and stops again is none.
pub(super) const HELD: Duration = Duration::from_millis(300);
/// A sit ends once no scenario has run for this long: the game's word flickers at a change.
pub(super) const ENDED: Duration = Duration::from_millis(300);
/// The player has settled once they moved less than [`STILL_WITHIN`] for this long (they move
/// while they sit down).
pub(super) const STILL_FOR: Duration = Duration::from_millis(300);
/// Metres: moving less than this is keeping still.
pub(super) const STILL_WITHIN: f32 = 0.05;
/// A player who never keeps still is taken as settled after this long.
pub(super) const SETTLED_AT_MOST: Duration = Duration::from_secs(3);

/// The seat as the game names it: its point's place and heading (degrees), and the scenario's
/// type (0 when the game did not say).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Point {
    pub at: [f32; 3],
    pub heading: f32,
    pub scenario: u32,
}

/// What the game says of the player this frame.
pub(super) struct Seen<'a> {
    /// On foot, alive and on their feet: a sit can be told.
    pub able: bool,
    /// The game has the player in a scenario.
    pub using: bool,
    pub position: [f32; 3],
    /// Degrees.
    pub heading: f32,
    /// The seat the game names, asked only once the player settled.
    pub point: &'a dyn Fn() -> Option<Point>,
}

/// A scenario of the player's, from its start to its end.
#[derive(Debug, Default)]
pub(super) struct Watch {
    using_since: Option<Instant>,
    idle_since: Option<Instant>,
    /// Where the player last moved to, and when.
    still: Option<([f32; 3], Instant)>,
    /// The seat, once the player settled in it.
    seat: Option<Sit>,
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3)
        .map(|axis| (a[axis] - b[axis]).powi(2))
        .sum::<f32>()
        .sqrt()
}

impl Watch {
    /// One frame: the sit to tell, if the player sits.
    pub(super) fn step(&mut self, seen: &Seen, now: Instant) -> Option<Sit> {
        if !seen.able {
            *self = Self::default();
            return None;
        }
        if !seen.using {
            let since = *self.idle_since.get_or_insert(now);
            if now.saturating_duration_since(since) >= ENDED {
                *self = Self::default();
            }
            return self.told(seen.position);
        }
        self.idle_since = None;
        let began = *self.using_since.get_or_insert(now);
        if self.seat.is_none() && self.settled(seen.position, began, now) {
            self.seat = Some(seat_of(seen, (seen.point)()));
        }
        self.told(seen.position)
    }

    /// Whether the player has settled in a scenario that began at `began`.
    fn settled(&mut self, position: [f32; 3], began: Instant, now: Instant) -> bool {
        let moved = self
            .still
            .is_none_or(|(at, _)| apart(at, position) > STILL_WITHIN);
        if moved {
            self.still = Some((position, now));
        }
        let held = now.saturating_duration_since(began);
        let still = self
            .still
            .is_some_and(|(_, since)| now.saturating_duration_since(since) >= STILL_FOR);
        held >= HELD && (still || held >= SETTLED_AT_MOST)
    }

    /// The seat while the player is at it.
    fn told(&self, position: [f32; 3]) -> Option<Sit> {
        self.seat
            .filter(|seat| seat.distance_to(position) <= REPORT_WITHIN)
    }
}

/// The seat: the game's point when it names one near the player, else where they settled.
fn seat_of(seen: &Seen, point: Option<Point>) -> Sit {
    match point.filter(|point| apart(point.at, seen.position) <= REPORT_WITHIN) {
        Some(point) => Sit {
            scenario: point.scenario,
            at: point.at,
            heading: wrap_heading(point.heading),
        },
        None => Sit {
            scenario: point.map_or(0, |point| point.scenario),
            at: seen.position,
            heading: wrap_heading(seen.heading),
        },
    }
}
