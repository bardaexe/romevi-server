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
//! [`LONGEST_CURVE`] is a straight line. An entity whose two samples are farther apart than their
//! speed explains was put there ([`put_there`]): it is not drawn on the way between them, but stays
//! at the first until the second's time. Past the newest sample a player is carried on along
//! its velocity, slowing evenly until it stands after [`MAX_EXTRAPOLATION`] (someone who stopped
//! is not run on past where they stand); an entity at its velocity for as long, and a vehicle
//! along its turn and the change of its speed too ([`Moving::carried_on`]).

use std::collections::VecDeque;

use super::catch_up::put_there;
use super::rotation::{blend_rotation, turned_on};
use super::{MAX_EXTRAPOLATION, MS_PER_SECOND};
use crate::entity::Body;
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
    let length = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let off = length(std::array::from_fn(|i| velocity[i] - chord[i]));
    let agrees = velocity.iter().all(|v| v.is_finite())
        && off <= VELOCITY_SLACK + VELOCITY_SLACK_SHARE * length(chord);
    if agrees { velocity } else { chord }
}

/// The seconds between two samples' times, in milliseconds.
fn seconds(from: f64, to: f64) -> f32 {
    ((to - from) / MS_PER_SECOND) as f32
}

/// For how long, in seconds, a vehicle is carried on along its turn and the change of its speed;
/// past it, it slows to a stand by [`MAX_EXTRAPOLATION`]. What it does next is the driver's, who
/// may have braked for a corner.
const FORESEEN: f32 = 0.15;
/// The seconds in which it slows then.
const SLOWS: f32 = (MAX_EXTRAPOLATION / MS_PER_SECOND) as f32 - FORESEEN;
/// The two samples a vehicle's change is read from are this far apart at most, in seconds...
const CHANGE_WITHIN: f32 = 0.2;
/// ...and this far at least: nearer ones say more of the clock than of the vehicle.
const CHANGE_AFTER: f32 = 0.012;
/// The greatest change of speed believed, in metres a second squared: a car's tyres at their
/// limit. A crash changes it more, and says nothing of what comes after.
const MOST_CHANGE: f32 = 25.0;

/// Something that moves: where, how it is turned, and its velocity.
#[derive(Clone, Copy, Debug)]
struct Moving {
    position: [f32; 3],
    rotation: [f32; 3],
    velocity: [f32; 3],
}

impl Moving {
    fn of_body(body: &Body) -> Self {
        Self {
            position: body.position,
            rotation: body.rotation,
            velocity: body.velocity,
        }
    }

    fn of_ride(ride: &Ride) -> Self {
        Self {
            position: ride.position,
            rotation: ride.rotation,
            velocity: ride.velocity,
        }
    }

    /// A vehicle `ahead` seconds after its newest sample (`self`), `gap` seconds before which it
    /// was as `before`: on along its turn and the change of its speed for [`FORESEEN`]. One that
    /// brakes stands; it does not go back.
    fn carried_on(&self, before: Option<(Self, f32)>, ahead: f32) -> Self {
        let told = before.filter(|(_, gap)| (CHANGE_AFTER..=CHANGE_WITHIN).contains(gap));
        let foreseen = ahead.min(FORESEEN);
        let change = told
            .map(|(before, gap)| {
                std::array::from_fn(|i| (self.velocity[i] - before.velocity[i]) / gap)
            })
            .filter(|change| dot(*change, *change) <= MOST_CHANGE * MOST_CHANGE)
            .unwrap_or([0.0; 3]);
        let braking = -dot(change, self.velocity);
        let stands_after = if braking > 0.0 {
            dot(self.velocity, self.velocity) / braking
        } else {
            f32::INFINITY
        };
        let changing = foreseen.min(stands_after);
        let velocity: [f32; 3] = std::array::from_fn(|i| self.velocity[i] + change[i] * changing);
        let slowing = (ahead - foreseen).min(SLOWS);
        let on = foreseen - changing + slowing - slowing * slowing / (2.0 * SLOWS);
        Self {
            position: std::array::from_fn(|i| {
                self.position[i]
                    + (self.velocity[i] + velocity[i]) / 2.0 * changing
                    + velocity[i] * on
            }),
            rotation: told.map_or(self.rotation, |(before, gap)| {
                turned_on(before.rotation, self.rotation, foreseen / gap)
            }),
            velocity: velocity.map(|speed| speed * (1.0 - slowing / SLOWS)),
        }
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Where the bodies put an entity at `time`; `vehicle`: it is one, and is carried on along its
/// turn and the change of its speed ([`Moving::carried_on`]).
pub(super) fn body_at(bodies: &VecDeque<(f64, Body)>, time: f64, vehicle: bool) -> Option<Body> {
    let (first_at, first) = *bodies.front()?;
    if time <= first_at {
        return Some(first);
    }
    let after = bodies.partition_point(|(at, _)| *at <= time);
    if after == bodies.len() {
        let (at, last) = *bodies.back()?;
        let ahead = ((time - at).min(MAX_EXTRAPOLATION) / MS_PER_SECOND) as f32;
        // Held still past that: a copy is not to walk or be pushed on the spot by a speed that
        // nobody has any more.
        let velocity = if time - at > MAX_EXTRAPOLATION {
            [0.0; 3]
        } else {
            last.velocity
        };
        if vehicle {
            let before = bodies.iter().rev().nth(1);
            let before = before.map(|(then, body)| (Moving::of_body(body), seconds(*then, at)));
            let on = Moving::of_body(&last).carried_on(before, ahead);
            return Some(Body {
                position: on.position,
                rotation: on.rotation,
                velocity: on.velocity,
                ..last
            });
        }
        return Some(Body {
            velocity,
            position: std::array::from_fn(|i| last.position[i] + last.velocity[i] * ahead),
            ..last
        });
    }
    let (a_at, a) = bodies[after - 1];
    let (b_at, b) = bodies[after];
    let t = ((time - a_at) / (b_at - a_at)) as f32;
    let seconds = seconds(a_at, b_at);
    if put_there((a.position, a.velocity), (b.position, b.velocity), seconds) {
        return Some(a);
    }
    let segment = Segment {
        from: a.position,
        from_velocity: a.velocity,
        to: b.position,
        to_velocity: b.velocity,
        seconds,
    };
    Some(Body {
        position: segment.at(t),
        rotation: blend_rotation(a.rotation, b.rotation, t),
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

/// The shorter way round, in radians: a pose's heading.
fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let delta = (b - a + PI).rem_euclid(TAU) - PI;
    let angle = a + delta * t;
    (angle + PI).rem_euclid(TAU) - PI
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
        if let Some(ride) = last.ride() {
            let before = samples.iter().rev().nth(1);
            return rides_on((at, last, ride), before, seconds(at, time));
        }
        let gone = (time - at).min(MAX_EXTRAPOLATION);
        let slowed = 1.0 - gone / MAX_EXTRAPOLATION;
        let ahead = (gone * (1.0 + slowed) / 2.0 / MS_PER_SECOND) as f32;
        let action = last.action();
        let position = std::array::from_fn(|i| last.position()[i] + action.velocity[i] * ahead);
        return last
            .moved_to(position, last.heading())
            .ok()?
            .with_action(Action {
                velocity: action.velocity.map(|part| part * slowed as f32),
                ..action
            })
            .ok()?
            .with_ride(last.ride().map(|ride| Ride {
                velocity: ride.velocity.map(|part| part * slowed as f32),
                ..ride
            }))
            .ok();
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
    moved(
        a,
        b,
        (segment.at(t), lerp_angle(a.heading(), b.heading(), t)),
        (t, gap),
    )
}

/// A player `ahead` seconds after their newest sample `last`, taken at `at`, in the vehicle they
/// ride: carried on with it ([`Moving::carried_on`]).
fn rides_on(
    (at, last, ride): (f64, Transform, Ride),
    before: Option<&(f64, Transform)>,
    ahead: f32,
) -> Option<Transform> {
    let before = before.and_then(|(then, pose)| {
        let before = pose.ride().filter(|before| before.model == ride.model)?;
        Some((Moving::of_ride(&before), seconds(*then, at)))
    });
    let from = Moving::of_ride(&ride);
    let on = from.carried_on(before, ahead);
    let went: [f32; 3] = std::array::from_fn(|i| on.position[i] - from.position[i]);
    let turned = (on.rotation[2] - from.rotation[2]).to_radians();
    let heading = lerp_angle(last.heading(), last.heading() + turned, 1.0);
    last.moved_to(
        std::array::from_fn(|i| last.position()[i] + went[i]),
        heading,
    )
    .ok()?
    .with_action(Action {
        velocity: on.velocity,
        ..last.action()
    })
    .ok()?
    .with_ride(Some(Ride {
        position: on.position,
        rotation: on.rotation,
        velocity: on.velocity,
        ..ride
    }))
    .ok()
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
        (Some(ra), Some(rb)) if ra.model == rb.model && ra.seat == rb.seat => Some(Ride {
            position: Segment {
                from: ra.position,
                from_velocity: ra.velocity,
                to: rb.position,
                to_velocity: rb.velocity,
                seconds,
            }
            .at(t),
            rotation: blend_rotation(ra.rotation, rb.rotation, t),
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
}
