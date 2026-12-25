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
use crate::Transform;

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

/// Whether a player in the first sample was put where the second has them.
pub(super) fn teleported((from_at, from): (f64, Transform), (to_at, to): (f64, Transform)) -> bool {
    let went = apart(from.position(), to.position());
    let seconds = ((to_at - from_at) / MS_PER_SECOND) as f32;
    from.ride().is_none()
        && to.ride().is_none()
        && went > TELEPORT_LEAST
        && went > TELEPORT_SPEED * seconds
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

    /// `pose` as it is drawn at `local`: with what is left of the difference.
    pub(super) fn on(&self, pose: Transform, local: f64) -> Transform {
        let left = (-(local - self.since).max(0.0) / CATCH_UP).exp() as f32;
        if apart(self.place, [0.0; 3]) * left < SAME_PLACE
            && self.heading.abs() * left < SAME_HEADING
        {
            return pose;
        }
        let at = pose.position();
        let place = std::array::from_fn(|k| at[k] + self.place[k] * left);
        let heading = pose.heading() + self.heading * left;
        pose.moved_to(place, (heading + PI).rem_euclid(TAU) - PI)
            .unwrap_or(pose)
    }
}
