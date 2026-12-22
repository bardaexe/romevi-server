// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A copy whose physics sleeps while its driver sets off. A car at rest some way from the camera
//! stops simulating: the velocity it is given is read back as nothing, and it sets off only once
//! its driver is going fast enough for something else to wake it, late and behind. A copy dead
//! still while its driver moves off along its nose, and is not slowing, is woken with a speed
//! along its nose. Pure: the clock is passed in.

use std::time::{Duration, Instant};

use romevi_session::entity::Body;

use super::push::{Seen, radians};

/// A copy slower than this across, in metres a second, is dead still: asleep, as the game left
/// it. A copy awake and setting off, or braking, reads more.
pub(super) const ASLEEP_SPEED: f32 = 0.05;
/// Its driver going at least this fast across, in metres a second, sets off: the speed from
/// which a copy is pushed rather than left to rest.
pub(super) const MOVE_OFF_SPEED: f32 = 0.3;
/// The share of the driver's speed across that must be along the copy's nose (either way) for
/// a speed along it to take the copy where the driver goes.
const ALONG_NOSE_SHARE: f32 = 0.7;
/// A copy made less than this long ago is left alone: it is still settling.
pub(super) const SETTLING: Duration = Duration::from_secs(1);
/// A copy is woken at most this often.
pub(super) const WAKE_EVERY: Duration = Duration::from_millis(500);

/// What a copy keeps for its waking between frames.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Waking {
    /// When it was first followed.
    pub(super) since: Option<Instant>,
    /// When it was last woken.
    pub(super) woken: Option<Instant>,
    /// Its driver's speed across last frame, in metres a second.
    pub(super) driver_speed: f32,
}

/// The speed along its nose (backward negative) that wakes `seen`, asleep while its driver
/// (`wanted`) sets off along it and is not slowing (`driver_before`: the driver's speed across
/// last frame); none otherwise.
pub(super) fn speed(seen: &Seen, wanted: &Body, driver_before: f32) -> Option<f32> {
    let across = wanted.velocity[0].hypot(wanted.velocity[1]);
    let asleep = seen.velocity[0].hypot(seen.velocity[1]) < ASLEEP_SPEED;
    if !(asleep && across >= MOVE_OFF_SPEED && across >= driver_before) {
        return None;
    }
    // The game's heading: 0 faces north (+y), turning left as it grows.
    let (sin, cos) = radians(seen.rotation[2]).sin_cos();
    let along = -sin * wanted.velocity[0] + cos * wanted.velocity[1];
    (along.is_finite() && along.abs() >= ALONG_NOSE_SHARE * across).then_some(along)
}

impl Waking {
    /// This frame's speed to wake the copy with, if it is to be woken: as [`speed`] says, once
    /// it has settled and not again within [`WAKE_EVERY`]. Notes the driver's speed for the next
    /// frame either way.
    pub(super) fn step(&mut self, seen: &Seen, wanted: &Body, now: Instant) -> Option<f32> {
        let since = *self.since.get_or_insert(now);
        let settled = now.saturating_duration_since(since) >= SETTLING;
        let rested = self
            .woken
            .is_none_or(|then| now.saturating_duration_since(then) >= WAKE_EVERY);
        let push = speed(seen, wanted, self.driver_speed).filter(|_| settled && rested);
        self.driver_speed = wanted.velocity[0].hypot(wanted.velocity[1]);
        if push.is_some() {
            self.woken = Some(now);
        }
        push
    }
}
