// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the others are shown of a player who stands still: their pose at most every
//! [`IDLE_REFRESH`], the first change at once.
//!
//! A game sends its player's pose every 50 ms whether it moved or not. A view sends a player's
//! entry as a delta, so a pose that did not change costs two bytes. What a still player can
//! still cost is a wobble: positions travel as their full 32-bit floats, headings in 1/65536 of
//! a turn and velocities in centimetres a second, so a body that settles by a fraction of a
//! millimetre, a heading that drifts by a hundredth of a degree or a parked car that rocks on its
//! springs under its rider sends that part again (12 bytes for a position), every view, to every
//! viewer. (How much the game's idle animation moves what a game reports needs checking in the
//! game; `status` counts the poses held back.)
//!
//! So a still pose (slower than [`STILL_SPEED`], the same gait, actions, model, fight and seat)
//! within [`PLACE_SLACK`] and [`TURN_SLACK`] of the pose last shown is not shown until
//! [`IDLE_REFRESH`] has passed since that one; then the newest goes. Anything else (a step, a
//! turn, drawing a weapon, getting in or out) goes at once. The server's own judgement (the
//! motion check, hits, what resources read) always uses the newest pose; only views are thinned.
//! A game needs no word of this: its playback measures only samples that changed.

use std::time::{Duration, Instant};

use romevi_session::{Ride, Transform};

/// The longest a still player's newest pose waits before the others are shown it.
pub(crate) const IDLE_REFRESH: Duration = Duration::from_millis(250);
/// A pose this near (metres) the one shown, and as still, is the same to the eye.
pub(crate) const PLACE_SLACK: f32 = 0.02;
/// A heading or vehicle rotation this near (degrees) the one shown is the same to the eye.
pub(crate) const TURN_SLACK: f32 = 0.5;
/// Slower than this (metres a second) a player, or the vehicle they sit in, is still.
pub(crate) const STILL_SPEED: f32 = 0.05;
/// Degrees in a full turn, to compare headings across 0.
const FULL_TURN: f32 = 360.0;

/// The pose last shown to the others, and when.
#[derive(Debug, Default)]
pub(crate) struct IdlePose {
    shown: Option<(Transform, Instant)>,
}

impl IdlePose {
    /// What the others are shown of a player whose newest pose is `newest`, at `now`: the pose
    /// shown before while `newest` is the same still pose and [`IDLE_REFRESH`] has not passed,
    /// else `newest` itself.
    pub(crate) fn show(&self, newest: Transform, now: Instant) -> Transform {
        match self.shown {
            Some((shown, at)) if now < at + IDLE_REFRESH && same_still(shown, newest) => shown,
            _ => newest,
        }
    }

    /// The player's newest accepted pose, at `now`: when the others would be shown it, it is
    /// the pose shown from now on.
    pub(crate) fn update(&mut self, newest: Option<Transform>, now: Instant) {
        self.shown = newest.and_then(|newest| {
            let held = self.show(newest, now) != newest;
            (!held).then_some((newest, now)).or(self.shown)
        });
    }
}

/// `a` and `b` are the same still pose: both still, alike in all but a wobble.
fn same_still(a: Transform, b: Transform) -> bool {
    still(a)
        && still(b)
        && a.model() == b.model()
        && a.action().gait == b.action().gait
        && a.action().flags == b.action().flags
        && a.combat() == b.combat()
        && near(a.position(), b.position())
        && turned_little(a.heading().to_degrees(), b.heading().to_degrees())
        && match (a.ride(), b.ride()) {
            (None, None) => true,
            (Some(a), Some(b)) => same_seat(a, b),
            _ => false,
        }
}

fn still(pose: Transform) -> bool {
    speed(pose.action().velocity) < STILL_SPEED
        && pose
            .ride()
            .is_none_or(|ride| speed(ride.velocity) < STILL_SPEED)
}

/// The same seat of the same vehicle, which is where it was.
fn same_seat(a: Ride, b: Ride) -> bool {
    a.model == b.model
        && a.seat == b.seat
        && near(a.position, b.position)
        && (0..3).all(|axis| turned_little(a.rotation[axis], b.rotation[axis]))
}

fn speed(velocity: [f32; 3]) -> f32 {
    velocity.iter().map(|v| v * v).sum::<f32>().sqrt()
}

fn near(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>() <= PLACE_SLACK * PLACE_SLACK
}

/// Two angles in degrees within [`TURN_SLACK`] of each other, the short way round.
fn turned_little(a: f32, b: f32) -> bool {
    let apart = (a - b).rem_euclid(FULL_TURN);
    apart.min(FULL_TURN - apart) <= TURN_SLACK
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::{Action, Combat, Gait};

    fn standing(x: f32, heading_degrees: f32) -> Transform {
        Transform::new([x, 5.0, 30.0], heading_degrees.to_radians()).unwrap()
    }

    fn after(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    #[test]
    fn a_still_player_s_wobble_is_shown_at_most_every_refresh() {
        let start = Instant::now();
        let mut idle = IdlePose::default();
        let first = standing(1.0, 90.0);
        idle.update(Some(first), start);
        // A millimetre and a tenth of a degree: the pose shown stays.
        let wobble = standing(1.001, 90.1);
        idle.update(Some(wobble), after(start, 50));
        assert_eq!(idle.show(wobble, after(start, 50)), first);
        assert_eq!(idle.show(wobble, after(start, 249)), first);
        // Once the refresh passed, the newest goes, and is what is held from then.
        let later = standing(1.002, 90.2);
        assert_eq!(idle.show(later, after(start, 250)), later);
        idle.update(Some(later), after(start, 250));
        assert_eq!(idle.show(standing(1.003, 90.2), after(start, 300)), later);
    }

    #[test]
    fn the_first_change_goes_at_once() {
        let start = Instant::now();
        let mut idle = IdlePose::default();
        idle.update(Some(standing(1.0, 90.0)), start);
        // A step of 5 cm, a turn of 5 degrees: at once.
        let step = standing(1.05, 90.0);
        assert_eq!(idle.show(step, after(start, 50)), step);
        let turn = standing(1.0, 95.0);
        assert_eq!(idle.show(turn, after(start, 50)), turn);
        // Starting to move in place, drawing a weapon, a new gait: at once.
        let moving = standing(1.0, 90.0)
            .with_action(Action {
                velocity: [1.0, 0.0, 0.0],
                gait: Gait::Walk,
                flags: 0,
            })
            .unwrap();
        assert_eq!(idle.show(moving, after(start, 50)), moving);
        let armed = standing(1.0, 90.0)
            .with_combat(Some(Combat {
                weapon: 7,
                health: 200,
                max_health: 200,
                aim: None,
            }))
            .unwrap();
        assert_eq!(idle.show(armed, after(start, 50)), armed);
        // Headings compare the short way round 0.
        idle.update(Some(standing(1.0, 359.9)), after(start, 400));
        assert_eq!(
            idle.show(standing(1.0, 0.2), after(start, 450)),
            standing(1.0, 359.9)
        );
    }

    #[test]
    fn a_player_with_no_pose_has_none_held() {
        let start = Instant::now();
        let mut idle = IdlePose::default();
        idle.update(Some(standing(1.0, 0.0)), start);
        idle.update(None, after(start, 50));
        let back = standing(1.001, 0.0);
        assert_eq!(idle.show(back, after(start, 100)), back);
    }
}
