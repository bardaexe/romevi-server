// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where samples put a player or an entity between two of them, or past the newest.

use std::collections::VecDeque;

use super::{MAX_EXTRAPOLATION, MS_PER_SECOND};
use crate::entity::{Body, FULL_TURN_DEGREES, HALF_TURN_DEGREES};
use crate::{Action, Ride, Transform};

/// Where the bodies put an entity at `time`.
pub(super) fn body_at(bodies: &VecDeque<(f64, Body)>, time: f64) -> Option<Body> {
    let (first_at, first) = *bodies.front()?;
    if time <= first_at {
        return Some(first);
    }
    let after = bodies.partition_point(|(at, _)| *at <= time);
    if after == bodies.len() {
        let (at, last) = *bodies.back()?;
        let ahead = ((time - at).min(MAX_EXTRAPOLATION) / MS_PER_SECOND) as f32;
        return Some(Body {
            position: std::array::from_fn(|i| last.position[i] + last.velocity[i] * ahead),
            ..last
        });
    }
    let (a_at, a) = bodies[after - 1];
    let (b_at, b) = bodies[after];
    let t = ((time - a_at) / (b_at - a_at)) as f32;
    Some(Body {
        position: lerp3(a.position, b.position, t),
        rotation: std::array::from_fn(|i| lerp_degrees(a.rotation[i], b.rotation[i], t)),
        velocity: lerp3(a.velocity, b.velocity, t),
        engine: lerp(a.engine, b.engine, t),
        body: lerp(a.body, b.body, t),
        flags: a.flags,
    })
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
    ]
}

/// The shorter way round, in radians.
fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let delta = (b - a + PI).rem_euclid(TAU) - PI;
    let angle = a + delta * t;
    (angle + PI).rem_euclid(TAU) - PI
}

/// The shorter way round, in degrees.
fn lerp_degrees(a: f32, b: f32, t: f32) -> f32 {
    let delta = (b - a + HALF_TURN_DEGREES).rem_euclid(FULL_TURN_DEGREES) - HALF_TURN_DEGREES;
    a + delta * t
}

/// Where the samples put a player at `time`.
pub(super) fn pose_at(samples: &VecDeque<(f64, Transform)>, time: f64) -> Option<Transform> {
    let (first_at, first) = *samples.front()?;
    if time <= first_at {
        return Some(first);
    }
    let after = samples.partition_point(|(at, _)| *at <= time);
    if after == samples.len() {
        let (at, last) = *samples.back()?;
        let ahead = ((time - at).min(MAX_EXTRAPOLATION) / MS_PER_SECOND) as f32;
        let velocity = last.action().velocity;
        let position = std::array::from_fn(|i| last.position()[i] + velocity[i] * ahead);
        return moved(last, last, position, last.heading(), 0.0);
    }
    let (a_at, a) = samples[after - 1];
    let (b_at, b) = samples[after];
    let t = ((time - a_at) / (b_at - a_at)) as f32;
    moved(
        a,
        b,
        lerp3(a.position(), b.position(), t),
        lerp_angle(a.heading(), b.heading(), t),
        t,
    )
}

/// `a` moved to `position` and `heading`, its velocity and ride blended towards `b` by `t`. What
/// cannot be blended (gait, actions, seat, weapon) is `a`'s until `b` is reached.
fn moved(
    a: Transform,
    b: Transform,
    position: [f32; 3],
    heading: f32,
    t: f32,
) -> Option<Transform> {
    let ride = match (a.ride(), b.ride()) {
        (Some(ra), Some(rb)) if ra.model == rb.model && ra.seat == rb.seat => Some(Ride {
            position: lerp3(ra.position, rb.position, t),
            rotation: std::array::from_fn(|i| lerp_degrees(ra.rotation[i], rb.rotation[i], t)),
            velocity: lerp3(ra.velocity, rb.velocity, t),
            ..ra
        }),
        (ride, _) => ride,
    };
    Transform::new(position, heading)
        .ok()?
        .with_action(Action {
            velocity: lerp3(a.action().velocity, b.action().velocity, t),
            ..a.action()
        })
        .ok()?
        .with_model(a.model())
        .with_ride(ride)
        .ok()?
        .with_combat(a.combat())
        .ok()
}
