// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where samples put a player or an entity between two of them, or past the newest.
//!
//! Between two samples the place follows a cubic Hermite curve: it leaves the first at that
//! sample's velocity and reaches the second at its, so a player rounding a corner is drawn
//! round it, not along a polygon whose corners jerk at every sample. A sample's velocity is
//! believed only when it agrees with the segment's chord (the straight line between the two
//! places over the time between them) within [`VELOCITY_SLACK`] plus [`VELOCITY_SLACK_SHARE`] of
//! the chord's speed; otherwise the chord's velocity is used there, so a stale or wrong velocity
//! (a stop, a teleport, a ragdoll) cannot swing the curve past the samples. A segment longer than
//! [`LONGEST_CURVE`] is a straight line. Two samples farther apart than their speed explains (a
//! teleport, a respawn, a vehicle put somewhere else) are a jump: the copy is not drawn on the
//! line between them, but stays at the first until the second's time and is then at the second.
//! Past the newest sample a player is carried on at its velocity for at most
//! [`MAX_EXTRAPOLATION`].

use std::collections::VecDeque;

use super::{MAX_EXTRAPOLATION, MS_PER_SECOND};
use crate::entity::{Body, FULL_TURN_DEGREES, HALF_TURN_DEGREES};
use crate::{Action, Ride, Transform};

/// How far (metres a second) a sample's velocity may be from its segment's chord velocity and
/// still be believed, besides [`VELOCITY_SLACK_SHARE`] of the chord's speed.
pub(super) const VELOCITY_SLACK: f32 = 2.0;
/// The share of the chord's speed a sample's velocity may differ from it by, besides
/// [`VELOCITY_SLACK`]: a fast runner's velocity is believed within more.
pub(super) const VELOCITY_SLACK_SHARE: f32 = 0.5;
/// A segment longer than this, in seconds, is a straight line: velocities that far apart say
/// nothing of the path between.
pub(super) const LONGEST_CURVE: f32 = 1.0;
/// How many times the distance the faster of two samples' speeds covers over the time between
/// them a segment may be, besides [`JUMP_MARGIN`], before it is a jump rather than a move.
pub(super) const JUMP_SPEED_SHARE: f32 = 2.0;
/// Metres two samples may be apart besides [`JUMP_SPEED_SHARE`] of what their speed explains
/// before it is a jump: a stumble, a ragdoll or a shove from a standstill is not one.
pub(super) const JUMP_MARGIN: f32 = 10.0;

/// Two samples' places and velocities, `seconds` apart.
#[derive(Clone, Copy, Debug)]
pub(super) struct Segment {
    pub(super) from: [f32; 3],
    pub(super) from_velocity: [f32; 3],
    pub(super) to: [f32; 3],
    pub(super) to_velocity: [f32; 3],
    pub(super) seconds: f32,
}

impl Segment {
    /// Whether the two places are farther apart than the samples' speeds explain: a jump, not
    /// drawn as a move along the way.
    pub(super) fn jumped(&self) -> bool {
        let speed = length(self.from_velocity).max(length(self.to_velocity));
        let distance = length(std::array::from_fn(|i| self.to[i] - self.from[i]));
        distance > JUMP_SPEED_SHARE * speed * self.seconds.max(0.0) + JUMP_MARGIN
    }

    /// The place `t` (0 to 1) of the way along: on the cubic Hermite curve, each end's velocity
    /// believed only when it agrees with the chord.
    pub(super) fn at(&self, t: f32) -> [f32; 3] {
        if !(self.seconds > 0.0 && self.seconds <= LONGEST_CURVE) {
            return lerp3(self.from, self.to, t);
        }
        let chord: [f32; 3] = std::array::from_fn(|i| (self.to[i] - self.from[i]) / self.seconds);
        let from_velocity = believed(self.from_velocity, chord);
        let to_velocity = believed(self.to_velocity, chord);
        let (t2, t3) = (t * t, t * t * t);
        let from_weight = 2.0 * t3 - 3.0 * t2 + 1.0;
        let from_slope = (t3 - 2.0 * t2 + t) * self.seconds;
        let to_weight = 3.0 * t2 - 2.0 * t3;
        let to_slope = (t3 - t2) * self.seconds;
        std::array::from_fn(|i| {
            from_weight * self.from[i]
                + from_slope * from_velocity[i]
                + to_weight * self.to[i]
                + to_slope * to_velocity[i]
        })
    }
}

/// `velocity` when it agrees with `chord`, else `chord`.
fn believed(velocity: [f32; 3], chord: [f32; 3]) -> [f32; 3] {
    let off = length(std::array::from_fn(|i| velocity[i] - chord[i]));
    let agrees = velocity.iter().all(|v| v.is_finite())
        && off <= VELOCITY_SLACK + VELOCITY_SLACK_SHARE * length(chord);
    if agrees { velocity } else { chord }
}

/// The length of a vector; NaN when any part is not finite.
fn length(vector: [f32; 3]) -> f32 {
    (vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2]).sqrt()
}

/// The seconds between two samples' times, in milliseconds.
fn seconds(from: f64, to: f64) -> f32 {
    ((to - from) / MS_PER_SECOND) as f32
}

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
    let segment = Segment {
        from: a.position,
        from_velocity: a.velocity,
        to: b.position,
        to_velocity: b.velocity,
        seconds: seconds(a_at, b_at),
    };
    if segment.jumped() {
        return Some(a);
    }
    Some(Body {
        position: segment.at(t),
        rotation: std::array::from_fn(|i| lerp_degrees(a.rotation[i], b.rotation[i], t)),
        velocity: lerp3(a.velocity, b.velocity, t),
        engine: lerp(a.engine, b.engine, t),
        body: lerp(a.body, b.body, t),
        ..a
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
        return moved(last, last, (position, last.heading()), (0.0, 0.0));
    }
    let (a_at, a) = samples[after - 1];
    let (b_at, b) = samples[after];
    let t = ((time - a_at) / (b_at - a_at)) as f32;
    let gap = seconds(a_at, b_at);
    let segment = Segment {
        from: a.position(),
        from_velocity: a.action().velocity,
        to: b.position(),
        to_velocity: b.action().velocity,
        seconds: gap,
    };
    if segment.jumped() {
        return Some(a);
    }
    moved(
        a,
        b,
        (segment.at(t), lerp_angle(a.heading(), b.heading(), t)),
        (t, gap),
    )
}

/// `a` moved to `position` and `heading`, its velocity and ride blended towards `b` by `t` of
/// the way along a segment of `seconds` (the ride's place on the same curve as a player's).
/// What cannot be blended (gait, actions, seat, weapon) is `a`'s until `b` is reached.
fn moved(
    a: Transform,
    b: Transform,
    (position, heading): ([f32; 3], f32),
    (t, seconds): (f32, f32),
) -> Option<Transform> {
    let ride = match (a.ride(), b.ride()) {
        (Some(ra), Some(rb)) if ra.model == rb.model && ra.seat == rb.seat => {
            Some(ride_between(ra, rb, (t, seconds)))
        }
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

/// The ride `t` of the way from `ra` to `rb` over a segment of `seconds`, on the same curve as a
/// player's; `ra` held when the two are a jump apart.
fn ride_between(ra: Ride, rb: Ride, (t, seconds): (f32, f32)) -> Ride {
    let segment = Segment {
        from: ra.position,
        from_velocity: ra.velocity,
        to: rb.position,
        to_velocity: rb.velocity,
        seconds,
    };
    if segment.jumped() {
        return ra;
    }
    Ride {
        position: segment.at(t),
        rotation: std::array::from_fn(|i| lerp_degrees(ra.rotation[i], rb.rotation[i], t)),
        velocity: lerp3(ra.velocity, rb.velocity, t),
        ..ra
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(from_velocity: [f32; 3], to_velocity: [f32; 3], seconds: f32) -> Segment {
        Segment {
            from: [0.0; 3],
            from_velocity,
            to: [1.0, 0.0, 0.0],
            to_velocity,
            seconds,
        }
    }

    #[test]
    fn velocities_along_the_chord_give_the_straight_line() {
        // One metre in 50 ms is 20 m/s: both ends say so.
        let line = segment([20.0, 0.0, 0.0], [20.0, 0.0, 0.0], 0.05);
        for step in 0..=10 {
            let t = step as f32 / 10.0;
            let at = line.at(t);
            assert!(
                (at[0] - t).abs() < 1e-5 && at[1].abs() < 1e-6,
                "{t}: {at:?}"
            );
        }
    }

    #[test]
    fn a_turn_is_drawn_round_and_ends_on_the_samples() {
        // Running north at the first sample, east at the second: the curve leaves northwards
        // and keeps to the samples at both ends.
        let corner = Segment {
            from: [0.0; 3],
            from_velocity: [0.0, 5.0, 0.0],
            to: [0.25, 0.25, 0.0],
            to_velocity: [5.0, 0.0, 0.0],
            seconds: 0.1,
        };
        assert_eq!(corner.at(0.0), [0.0; 3]);
        let end = corner.at(1.0);
        assert!((end[0] - 0.25).abs() < 1e-6 && (end[1] - 0.25).abs() < 1e-6);
        let early = corner.at(0.25);
        assert!(early[1] > early[0], "it leaves northwards: {early:?}");
    }

    #[test]
    fn a_velocity_that_disagrees_with_the_chord_does_not_overshoot() {
        // The first sample still says 30 m/s east, but the player went 1 m in a second: the
        // curve never passes the second sample nor goes back past the first.
        let stale = segment([30.0, 0.0, 0.0], [0.0; 3], 1.0);
        let wild = segment([-30.0, 0.0, 0.0], [f32::NAN, 0.0, 0.0], 0.5);
        for curve in [stale, wild] {
            for step in 0..=20 {
                let at = curve.at(step as f32 / 20.0);
                assert!((-1e-6..=1.0 + 1e-6).contains(&at[0]), "{at:?}");
            }
        }
        // Believed: within 2 m/s and half the chord's speed of it.
        assert_eq!(
            believed([21.0, 0.0, 0.0], [20.0, 0.0, 0.0]),
            [21.0, 0.0, 0.0]
        );
        assert_eq!(
            believed([33.0, 0.0, 0.0], [20.0, 0.0, 0.0]),
            [20.0, 0.0, 0.0]
        );
    }

    #[test]
    fn a_long_segment_is_a_straight_line() {
        let long = segment([0.0, 9.0, 0.0], [0.0, -9.0, 0.0], LONGEST_CURVE + 0.5);
        assert_eq!(long.at(0.5), [0.5, 0.0, 0.0]);
    }

    fn body(x: f32, vx: f32) -> Body {
        Body {
            velocity: [vx, 0.0, 0.0],
            ..Body::at([x, 0.0, 0.0], 0.0)
        }
    }

    fn pose(x: f32, vx: f32) -> Transform {
        Transform::new([x, 0.0, 0.0], 0.0)
            .unwrap()
            .with_action(Action {
                velocity: [vx, 0.0, 0.0],
                ..Action::default()
            })
            .unwrap()
    }

    #[test]
    fn a_jump_is_farther_than_twice_what_the_speed_explains_and_ten_metres() {
        // At 20 m/s over half a second: 10 m explained, so up to 2 × 10 + 10 = 30 m is a move.
        let move_or_jump = |distance: f32| Segment {
            from: [0.0; 3],
            from_velocity: [20.0, 0.0, 0.0],
            to: [distance, 0.0, 0.0],
            to_velocity: [0.0; 3],
            seconds: 0.5,
        };
        assert!(!move_or_jump(29.9).jumped());
        assert!(move_or_jump(30.1).jumped());
        // Standing still, a few metres (a shove, a ragdoll) is still a move.
        assert!(!segment([0.0; 3], [0.0; 3], 0.05).jumped());
    }

    #[test]
    fn an_entity_that_jumps_stays_until_the_new_sample_then_is_there() {
        // 500 m in 100 ms at 10 m/s: a teleport.
        let bodies = VecDeque::from([(1000.0, body(0.0, 10.0)), (1100.0, body(500.0, 10.0))]);
        for time in [1001.0, 1050.0, 1099.0] {
            assert_eq!(body_at(&bodies, time).unwrap().position, [0.0; 3], "{time}");
        }
        assert_eq!(body_at(&bodies, 1100.0).unwrap().position[0], 500.0);
        // A drive that its speed explains is still drawn between.
        let drive = VecDeque::from([(1000.0, body(0.0, 10.0)), (1100.0, body(1.0, 10.0))]);
        let middle = body_at(&drive, 1050.0).unwrap().position[0];
        assert!((middle - 0.5).abs() < 1e-3, "{middle}");
    }

    #[test]
    fn a_player_who_jumps_stays_until_the_new_sample_then_is_there() {
        let samples = VecDeque::from([(2000.0, pose(0.0, 5.0)), (2050.0, pose(-80.0, 0.0))]);
        assert_eq!(pose_at(&samples, 2025.0).unwrap().position(), [0.0; 3]);
        assert_eq!(pose_at(&samples, 2050.0).unwrap().position()[0], -80.0);
        let run = VecDeque::from([(2000.0, pose(0.0, 5.0)), (2050.0, pose(0.25, 5.0))]);
        let middle = pose_at(&run, 2025.0).unwrap().position()[0];
        assert!((middle - 0.125).abs() < 1e-3, "{middle}");
    }

    #[test]
    fn a_ride_that_jumps_stays_until_the_new_sample() {
        let ride = |x: f32| Ride {
            position: [x, 0.0, 0.0],
            rotation: [0.0; 3],
            velocity: [0.0; 3],
            model: 1,
            seat: crate::DRIVER,
        };
        let (from, to) = (ride(0.0), ride(300.0));
        assert_eq!(ride_between(from, to, (0.5, 0.1)), from);
        let near = ride_between(from, ride(2.0), (0.5, 0.1));
        assert!((near.position[0] - 1.0).abs() < 1e-3, "{near:?}");
    }
}
