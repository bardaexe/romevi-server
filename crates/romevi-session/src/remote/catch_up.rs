// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What is drawn of a player going over to where a new sample says they are.
//!
//! While samples are late a player is carried on by their last velocity. The sample that comes
//! then says where they really went, and drawing that at once is a jump. So the difference
//! between what was drawn and what is right is kept, and let go: two thirds of it every
//! [`CATCH_UP`], so samples that come meanwhile do not begin it anew. A player who was put somewhere else ([`teleported`]) is drawn there at once.

use std::f32::consts::{PI, TAU};

use super::MS_PER_SECOND;
use crate::{Ride, Transform};

/// How long two thirds of a difference take to go, in milliseconds.
const CATCH_UP: f64 = 100.0;
/// A player farther than this (metres) from their last sample...
const TELEPORT_LEAST: f32 = 5.0;
/// ...who would have had to go faster than this (metres a second) was put there: faster than a
/// fall or anything a player is thrown by.
const TELEPORT_SPEED: f32 = 90.0;
/// Differences below these (metres, radians) are nothing to go over.
const SAME_PLACE: f32 = 0.001;
const SAME_HEADING: f32 = 0.001;

/// The difference between what was drawn and what is right, when a sample changed it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct CatchUp {
    place: [f32; 3],
    heading: f32,
    /// This game's milliseconds then.
    since: f64,
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

/// A vehicle whose two places are farther apart than this many times what the faster of the two
/// speeds covers in between...
const RIDE_SPEED_SHARE: f32 = 2.0;
/// ...and this many metres more was put there: a crash or a drop from a height is a move.
const RIDE_MARGIN: f32 = 10.0;

/// Whether something with these two places and velocities, `seconds` apart, was put at the second
/// place rather than moved there: a vehicle a player rides, a shared entity.
pub(super) fn put_there(
    (from, from_velocity): ([f32; 3], [f32; 3]),
    (to, to_velocity): ([f32; 3], [f32; 3]),
    seconds: f32,
) -> bool {
    let speed = |velocity| apart(velocity, [0.0; 3]);
    let explained = speed(from_velocity).max(speed(to_velocity)) * seconds;
    apart(from, to) > RIDE_SPEED_SHARE * explained + RIDE_MARGIN
}

/// Whether the vehicle a player rides was put where the second sample has it.
fn ride_put(from: &Ride, to: &Ride, seconds: f32) -> bool {
    put_there(
        (from.position, from.velocity),
        (to.position, to.velocity),
        seconds,
    )
}

/// Whether a player in the first sample was put where the second has them, on foot or with the
/// vehicle they ride.
pub(super) fn teleported((from_at, from): (f64, Transform), (to_at, to): (f64, Transform)) -> bool {
    let went = apart(from.position(), to.position());
    let seconds = ((to_at - from_at) / MS_PER_SECOND) as f32;
    match (from.ride(), to.ride()) {
        (None, None) => went > TELEPORT_LEAST && went > TELEPORT_SPEED * seconds,
        (Some(from), Some(to)) => from.model == to.model && ride_put(&from, &to, seconds),
        _ => false,
    }
}

impl CatchUp {
    /// From what was drawn (`before`) to what is right (`after`), beginning at `local`.
    pub(super) fn from(before: &Transform, after: &Transform, local: f64) -> Self {
        let (was, is) = (before.position(), after.position());
        let heading = (before.heading() - after.heading() + PI).rem_euclid(TAU) - PI;
        if apart(was, is) < SAME_PLACE && heading.abs() < SAME_HEADING {
            return Self::default();
        }
        Self {
            place: std::array::from_fn(|k| was[k] - is[k]),
            heading,
            since: local,
        }
    }

    /// From one place to another, beginning at `local`: a shared entity, which is turned at once.
    pub(super) fn between(was: [f32; 3], is: [f32; 3], local: f64) -> Self {
        if apart(was, is) < SAME_PLACE {
            return Self::default();
        }
        Self {
            place: std::array::from_fn(|k| was[k] - is[k]),
            heading: 0.0,
            since: local,
        }
    }

    /// The share of the difference that is left at `local`.
    fn left(&self, local: f64) -> f32 {
        (-(local - self.since).max(0.0) / CATCH_UP).exp() as f32
    }

    /// Where something that is right at `at` is drawn at `local`.
    pub(super) fn place(&self, at: [f32; 3], local: f64) -> [f32; 3] {
        let left = self.left(local);
        std::array::from_fn(|k| at[k] + self.place[k] * left)
    }

    /// `pose` as it is drawn at `local`: with what is left of the difference.
    pub(super) fn on(&self, pose: Transform, local: f64) -> Transform {
        let left = self.left(local);
        if apart(self.place, [0.0; 3]) * left < SAME_PLACE
            && self.heading.abs() * left < SAME_HEADING
        {
            return pose;
        }
        let heading = pose.heading() + self.heading * left;
        // The vehicle a player rides goes over with them.
        let ride = pose.ride().map(|ride| Ride {
            position: self.place(ride.position, local),
            ..ride
        });
        pose.moved_to(
            self.place(pose.position(), local),
            (heading + PI).rem_euclid(TAU) - PI,
        )
        .and_then(|moved| moved.with_ride(ride))
        .unwrap_or(pose)
    }
}
