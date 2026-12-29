// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The motion check: whether the server believes where a member says their character is.
//!
//! Each member's game runs its own character and reports it. The server compares every pose
//! with the last one it accepted from that member, timed by when the server received each: a
//! pose that moved faster than [`MAX_SPEED`] since then, that sits at a height outside
//! [`HEIGHT`] or that lies past [`MAP_LIMIT`] across the map, is not stored, so no one else is
//! shown it. The member's own game is never corrected; it is simply not believed until it
//! comes back within reach. Only a spawn or a teleport the server authorised
//! ([`MotionCheck::authorize_teleport`]) moves a player far.
//!
//! A pose at exactly the map's origin with no health is not stored either ([`lost_body`]): it is
//! what a game reads of a character it no longer has, not a place or a death.
//!
//! [`sanitize`] also takes out of a pose the vehicle or the aim point the server does not
//! believe, keeping the rest. [`IdlePose`] is what the others are shown of a player standing
//! still: their newest pose at most every [`idle::IDLE_REFRESH`].
//!
//! The limits are generous placeholders rather than values measured in play; they can be
//! tuned later, on the server alone, without any game changing.

use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

mod idle;
pub(crate) use idle::IdlePose;

use romevi_session::datagram::TAKEN_EARLY;
use romevi_session::entity::MAP_LIMIT;
use romevi_session::{Combat, Error, Transform, action};

use crate::config::{Setting, Value, place};
use crate::world::checks::Check;

/// The most a pose may move per second of receive time, in metres: more than any vehicle
/// covers between two samples.
pub(crate) const MAX_SPEED: f32 = 150.0;
/// The heights (metres) a pose may have.
pub(crate) const HEIGHT: RangeInclusive<f32> = -1000.0..=10_000.0;
/// The first pose after one that was not measured has this long to spare, in seconds.
const FIRST_SPARE: f32 = 0.05;
/// The most time a member's samples keep to spare, in seconds: a burst after a stall must not look
/// like a jump, and the line brings together at most what the server takes early. Time that was not
/// used for travel is kept, not given anew with each sample: how often a game sends changes nothing.
const MOST_SPARE: f32 = TAKEN_EARLY.as_millis() as f32 / 1000.0;
/// A longer gap counts as this long, so a silent member cannot save up travel.
const MAX_INTERVAL: Duration = Duration::from_secs(3);
/// The setting that says what a pose too far away after a silence gets.
pub(crate) const SILENT_TRAVEL: &str = "silent_travel_check";
/// A player on foot earns travel at [`MAX_SPEED`] for this long after their last pose, and at
/// [`FOOT_SPEED`] from then on: a character on foot does not cross the map while their game is
/// silent.
const SILENCE: Duration = Duration::from_secs(1);
/// Faster than any character on foot, in metres a second.
const FOOT_SPEED: f32 = 12.0;

/// The setting of the motion check.
pub(crate) const SETTINGS: &[Setting] = &[Setting::live(
    SILENT_TRAVEL,
    place("world", "silent_travel_check"),
    Check::TAKES,
    Value::Word("log"),
    module_path!(),
)];
/// How far a reported vehicle may be from its rider (in a long vehicle the seat is metres
/// from its middle).
const RIDE_SLACK: f32 = 15.0;
/// How far a reported aim point may be from the player.
const AIM_REACH: f32 = 500.0;

/// One member's motion check. The caller holds the lobby lock for every call.
#[derive(Debug, Default)]
pub(crate) struct MotionCheck {
    /// The pose last accepted or authorised, and when.
    baseline: Option<(Transform, Instant)>,
    /// Seconds of travel earned up to the baseline and not used, at most [`MOST_SPARE`].
    spare: f32,
    /// The baseline is where the player came back to after a lost connection, maybe in mid-air: their
    /// game sets them down below it before it shows them.
    comes_down: bool,
}

impl MotionCheck {
    /// Whether a member's sample, received at `now`, is stored. A sample with no pose is, and
    /// leaves the baseline as it was.
    #[cfg(test)]
    pub(crate) fn accept(&mut self, pose: Option<Transform>, now: Instant) -> bool {
        self.accept_at(pose, now, 1.0)
    }

    /// [`MotionCheck::accept`] for one who may be `faster` times as fast as usual: a resource
    /// raised the top speed of the vehicle they sit in.
    pub(crate) fn accept_at(&mut self, pose: Option<Transform>, now: Instant, faster: f32) -> bool {
        let Some(pose) = pose else {
            return true;
        };
        if !on_map(pose) || lost_body(pose) {
            return false;
        }
        let mut spare = FIRST_SPARE;
        if let Some((last, then)) = self.baseline
            && !(self.comes_down && is_below(last, pose))
        {
            let gap = now.saturating_duration_since(then).min(MAX_INTERVAL);
            let earned = gap.as_secs_f32() + self.spare;
            let used = between(last, pose) / (MAX_SPEED * faster);
            if used > earned {
                return false;
            }
            spare = (earned - used).min(MOST_SPARE);
        }
        self.measured_from(pose, now, spare);
        true
    }

    /// The next pose is measured from `pose` at `now`, with `spare` seconds to spare.
    fn measured_from(&mut self, pose: Transform, now: Instant, spare: f32) {
        self.baseline = Some((pose, now));
        self.spare = spare;
        self.comes_down = false;
    }

    /// How far `pose`, on foot at `now`, is from the last one accepted, when that is farther than
    /// a character on foot gets after a silence. None for one that rides, falls, swims or is
    /// thrown, in either pose: something else carried them on.
    pub(crate) fn beyond_silence(&self, pose: Transform, now: Instant) -> Option<f32> {
        let (last, then) = self.baseline?;
        let silent = now.saturating_duration_since(then);
        if silent <= SILENCE || carried_on(last) || carried_on(pose) {
            return None;
        }
        let run = FOOT_SPEED * (silent - SILENCE).as_secs_f32();
        let reach = MAX_SPEED * SILENCE.as_secs_f32() + run;
        Some(between(last, pose)).filter(|moved| *moved > reach)
    }

    /// The server put the player at `pose`: it becomes the baseline, unless it is off the map.
    pub(crate) fn authorize_teleport(&mut self, pose: Transform, now: Instant) -> bool {
        if !on_map(pose) {
            return false;
        }
        self.measured_from(pose, now, FIRST_SPARE);
        true
    }

    /// [`MotionCheck::authorize_teleport`] for the first spawn after a lost connection: the first pose
    /// after it may be any way straight below `pose`.
    pub(crate) fn authorize_return(&mut self, pose: Transform, now: Instant) -> bool {
        self.comes_down = self.authorize_teleport(pose, now);
        self.comes_down
    }

    /// Forget the baseline: the next pose on the map is taken wherever it is.
    pub(crate) fn restart(&mut self) {
        self.baseline = None;
        self.comes_down = false;
    }
}

/// How far to the side of the place a player came back to they may be set down, in metres.
const SET_DOWN_WITHIN: f32 = 10.0;

/// Whether `pose` is straight below `place`.
fn is_below(place: Transform, pose: Transform) -> bool {
    let ([x, y, top], [east, north, height]) = (place.position(), pose.position());
    (east - x).hypot(north - y) <= SET_DOWN_WITHIN && height <= top
}

/// Whether something but their own feet moves the player in `pose`.
fn carried_on(pose: Transform) -> bool {
    pose.ride().is_some()
        || pose
            .action()
            .has(action::IN_VEHICLE | action::IN_AIR | action::RAGDOLL | action::SWIMMING)
}

/// Whether `pose` lies on the map: at a height in [`HEIGHT`], and no farther than
/// [`MAP_LIMIT`] from the centre along either axis across it. This holds for a member's
/// first pose too, which has no baseline to be measured against.
fn on_map(pose: Transform) -> bool {
    let [east, north, height] = pose.position();
    HEIGHT.contains(&height) && east.abs() <= MAP_LIMIT && north.abs() <= MAP_LIMIT
}

/// Whether `pose` is what a game reads of a character it has lost: exactly at the map's origin
/// with no health. A game reads a character that is no longer in its world there, and with no
/// health; taken, it would be the player's place and a death at the origin. No real place is
/// exactly the origin, and a living player held there (a script may put one there) has health.
fn lost_body(pose: Transform) -> bool {
    pose.position() == [0.0; 3] && pose.combat().is_some_and(|combat| combat.health == 0)
}

/// `pose` without the vehicle or aim point the server does not believe.
pub(crate) fn sanitize(pose: Transform) -> Transform {
    let centre = pose.position();
    let beyond = |point: [f32; 3], reach: f32| distance(point, centre) > reach;
    let drop_vehicle = match pose.ride() {
        Some(vehicle) => beyond(vehicle.position, RIDE_SLACK),
        None => false,
    };
    let drop_aim = match pose.combat() {
        Some(Combat {
            aim: Some(target), ..
        }) => beyond(target, AIM_REACH),
        _ => false,
    };
    // The parts were checked when the sample was read; a builder refusing now keeps the input.
    strip(pose, drop_vehicle, drop_aim).unwrap_or(pose)
}

/// `pose` on foot when `vehicle`, and with no aim point when `aim`.
fn strip(pose: Transform, vehicle: bool, aim: bool) -> Result<Transform, Error> {
    let mut out = pose;
    if vehicle {
        out = out.with_ride(None)?;
    }
    if let (true, Some(fight)) = (aim, out.combat()) {
        out = out.with_combat(Some(Combat { aim: None, ..fight }))?;
    }
    Ok(out)
}

/// The straight-line distance between two poses' positions.
fn between(a: Transform, b: Transform) -> f32 {
    distance(a.position(), b.position())
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let [x, y, z] = std::array::from_fn::<f32, 3, _>(|i| a[i] - b[i]);
    (x * x + y * y + z * z).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::{Action, Ride};

    fn at(x: f32, z: f32) -> Transform {
        Transform::new([x, 0.0, z], 0.0).unwrap()
    }

    fn east(x: f32) -> Option<Transform> {
        Some(at(x, 0.0))
    }

    fn secs(start: Instant, seconds: f32) -> Instant {
        start + Duration::from_secs_f32(seconds)
    }

    #[test]
    fn plausible_movement_passes_and_a_jump_is_refused() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert!(check.accept(east(0.0), start));
        assert!(check.accept(east(20.0), secs(start, 1.0)));
        assert!(check.accept(east(140.0), secs(start, 2.0)));
        assert!(!check.accept(east(740.0), secs(start, 3.0)));
        // Measured from the last pose accepted, not the one refused.
        assert!(check.accept(east(150.0), secs(start, 3.0)));
    }

    #[test]
    fn one_in_a_faster_vehicle_may_get_farther() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert!(check.accept(east(0.0), start));
        assert!(!check.accept(east(250.0), secs(start, 1.0)));
        assert!(check.accept_at(east(250.0), secs(start, 1.0), 2.0));
        assert!(!check.accept_at(east(600.0), secs(start, 2.0), 2.0));
    }

    #[test]
    fn heights_off_the_map_are_never_stored() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert!(!check.accept(Some(at(0.0, -2000.0)), start));
        assert!(!check.accept(Some(at(0.0, 15_000.0)), secs(start, 5.0)));
        assert!(check.accept(Some(at(0.0, 50.0)), secs(start, 6.0)));
        // The pose refused for its height never became the baseline.
        assert!(
            check
                .baseline
                .is_some_and(|(pose, _)| pose.position()[2] == 50.0)
        );
    }

    #[test]
    fn a_pose_and_a_teleport_far_from_the_game_s_own_world_are_taken() {
        let start = Instant::now();
        let far = Transform::new([29_000.0, -29_000.0, 50.0], 0.0).unwrap();
        let mut check = MotionCheck::default();
        assert!(check.authorize_teleport(far, start));
        assert!(check.accept(Some(far), secs(start, 1.0)));
    }

    #[test]
    fn places_past_the_map_s_edge_are_never_stored_even_first() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert!(!check.accept(east(1e30), start));
        assert!(!check.accept(Some(Transform::new([0.0, -1e30, 0.0], 0.0).unwrap()), start));
        assert!(!check.accept(east(MAP_LIMIT + 1.0), start));
        assert!(!check.authorize_teleport(at(-MAP_LIMIT - 1.0, 0.0), start));
        assert!(check.baseline.is_none());
        // The edge itself is on the map.
        assert!(check.accept(east(MAP_LIMIT), secs(start, 1.0)));
    }

    #[test]
    fn a_lost_body_at_the_origin_is_never_stored_but_a_living_player_there_is() {
        let start = Instant::now();
        let with_health = |pose: Transform, health| {
            pose.with_combat(Some(Combat {
                weapon: 0,
                health,
                max_health: 200,
                aim: None,
            }))
            .unwrap()
        };
        let origin = at(0.0, 0.0);
        let mut check = MotionCheck::default();
        assert!(
            !check.accept(Some(with_health(origin, 0)), start),
            "even first"
        );
        assert!(check.baseline.is_none());
        assert!(
            check.accept(Some(with_health(at(5.0, 0.0), 0)), start),
            "a death elsewhere"
        );
        assert!(!check.accept(Some(with_health(origin, 0)), secs(start, 1.0)));
        // Alive at the origin, or no health known there: a place like any other.
        assert!(check.accept(Some(with_health(origin, 150)), secs(start, 2.0)));
        assert!(check.accept(Some(origin), secs(start, 3.0)));
    }

    #[test]
    fn a_refused_jump_is_never_resynchronised() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert!(check.accept(east(0.0), start));
        assert!(!check.accept(east(3000.0), start));
        assert!(!check.accept(east(3000.0), secs(start, 2.5)));
        assert!(!check.accept(east(3000.0), secs(start, 10.0)));
    }

    #[test]
    fn a_sample_without_a_pose_keeps_the_baseline() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert!(check.accept(east(0.0), start));
        assert!(check.accept(None, start));
        assert!(!check.accept(east(3000.0), secs(start, 0.05)));
    }

    #[test]
    fn silence_earns_at_most_the_longest_gap() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert!(check.authorize_teleport(at(0.0, 0.0), start));
        assert!(check.accept(None, secs(start, 20.0)));
        // The allowance stopped growing at 3 s: 450 m.
        assert!(!check.accept(east(1000.0), secs(start, 40.0)));

        let mut check = MotionCheck::default();
        assert!(check.accept(east(0.0), start));
        assert!(check.accept(east(400.0), secs(start, 10.0)));
    }

    #[test]
    fn on_foot_a_silence_earns_one_second_and_then_a_run() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert_eq!(check.beyond_silence(at(3000.0, 0.0), start), None, "first");
        assert!(check.authorize_teleport(at(0.0, 0.0), start));
        let after = |seconds| secs(start, seconds);
        let beyond = |x, seconds| check.beyond_silence(at(x, 0.0), after(seconds));
        // Samples as they come are the speed limit's alone.
        assert_eq!(beyond(400.0, 1.0), None);
        assert_eq!(beyond(160.0, 2.0), None);
        assert_eq!(beyond(400.0, 2.0), Some(400.0));
        assert_eq!(beyond(400.0, 30.0), None, "a run of half a minute");
        // In a vehicle, in the air or thrown, now or before, they were carried on.
        let flagged = |flags| {
            at(400.0, 0.0)
                .with_action(Action {
                    flags,
                    ..Action::default()
                })
                .unwrap()
        };
        assert!(check.beyond_silence(flagged(0), after(2.0)).is_some());
        for flag in [action::IN_VEHICLE, action::IN_AIR, action::RAGDOLL] {
            assert_eq!(check.beyond_silence(flagged(flag), after(2.0)), None);
        }
        assert!(check.authorize_teleport(flagged(action::IN_VEHICLE), start));
        assert_eq!(check.beyond_silence(at(0.0, 0.0), after(2.0)), None);
    }

    #[test]
    fn an_authorised_place_becomes_the_baseline() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert!(check.accept(east(0.0), start));
        assert!(check.authorize_teleport(at(4000.0, 0.0), secs(start, 1.0)));
        assert!(check.accept(east(4002.0), secs(start, 1.05)));
    }

    #[test]
    fn an_authorised_place_authorises_nothing_else() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert!(check.authorize_teleport(at(100.0, 0.0), start));
        assert!(!check.accept(east(8100.0), secs(start, 0.05)));
    }

    #[test]
    fn bursts_keep_a_fair_allowance() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert!(check.accept(east(0.0), start));
        // The first 50 ms to spare allow 7.5 m, once.
        assert!(check.accept(east(6.0), start));
        assert!(!check.accept(east(14.0), start));
        assert!(check.accept(east(146.0), secs(start, 1.0)));
    }

    #[test]
    fn how_often_a_game_sends_does_not_change_how_fast_it_may_go() {
        let start = Instant::now();
        // Metres a second of one that moves evenly for ten seconds, and what comes of it.
        let refused = |every: f32, speed: f32| {
            let mut check = MotionCheck::default();
            (0..(10.0 / every) as u32)
                .map(|n| n as f32 * every)
                .filter(|at| !check.accept(east(at * speed), secs(start, *at)))
                .count()
        };
        for every in [0.05, 0.025, 0.016] {
            assert_eq!(refused(every, 140.0), 0, "{every}");
            assert!(refused(every, 200.0) > 0, "{every}");
        }
    }

    #[test]
    fn a_stall_whose_samples_come_together_is_no_jump() {
        let start = Instant::now();
        for every in [0.05, 0.025] {
            let mut check = MotionCheck::default();
            let sent = |n: u32| n as f32 * every;
            assert!(check.accept(east(0.0), start));
            // What was sent in 150 ms comes at once, from a car at 90 m/s; then as before.
            let held = (0.15 / every) as u32;
            for n in 1..40 {
                let came = sent(n.max(held));
                assert!(check.accept(east(sent(n) * 90.0), secs(start, came)), "{n}");
            }
        }
    }

    #[test]
    fn a_place_off_the_map_is_not_authorised() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert!(check.accept(east(0.0), start));
        assert!(!check.authorize_teleport(at(0.0, 20_000.0), secs(start, 1.0)));
        assert!(check.accept(east(3.0), secs(start, 1.05)));
    }

    #[test]
    fn who_came_back_in_mid_air_is_believed_on_the_ground_below_once() {
        let start = Instant::now();
        let at = |east: f32, height: f32| Transform::new([east, 0.0, height], 0.0).unwrap();
        let soon = secs(start, 0.05);
        let mut check = MotionCheck::default();
        assert!(check.authorize_return(at(0.0, 2000.0), start));
        assert!(!check.accept(Some(at(500.0, 30.0)), soon), "not elsewhere");
        assert!(check.accept(Some(at(1.0, 30.0)), soon));
        assert!(
            !check.accept(Some(at(1.0, -900.0)), secs(start, 0.1)),
            "once"
        );
        // Any other spawn or teleport is where the server said.
        assert!(check.authorize_teleport(at(0.0, 2000.0), start));
        assert!(!check.accept(Some(at(0.0, 30.0)), soon));
    }

    #[test]
    fn restart_forgets_the_baseline() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert!(check.accept(east(0.0), start));
        check.restart();
        assert!(check.accept(east(5000.0), secs(start, 0.05)));
    }

    fn equipped(ride_at: f32, aim_at: f32) -> Transform {
        let ride = Ride {
            model: 0x1234,
            seat: romevi_session::DRIVER,
            position: [10.0 + ride_at, 0.0, 5.0],
            rotation: [0.0; 3],
            velocity: [1.0, 0.0, 0.0],
        };
        let combat = Combat {
            weapon: 7,
            health: 180,
            max_health: 200,
            aim: Some([10.0, aim_at, 5.0]),
        };
        Transform::new([10.0, 0.0, 5.0], 1.5)
            .unwrap()
            .with_model(42)
            .with_action(Action {
                flags: action::IN_VEHICLE,
                ..Action::default()
            })
            .unwrap()
            .with_ride(Some(ride))
            .unwrap()
            .with_combat(Some(combat))
            .unwrap()
    }

    #[test]
    fn sanitize_keeps_what_it_believes_and_drops_the_rest() {
        let near = equipped(4.0, 60.0);
        assert_eq!(sanitize(near), near);
        // Exactly at the limits is kept.
        let edge = equipped(RIDE_SLACK, AIM_REACH);
        assert_eq!(sanitize(edge), edge);

        let far = equipped(16.0, 501.0);
        let kept = sanitize(far);
        assert_eq!(kept.position(), far.position());
        assert_eq!(kept.heading(), far.heading());
        assert_eq!(kept.action(), far.action());
        assert_eq!(kept.model(), far.model());
        assert_eq!(kept.ride(), None);
        assert_eq!(
            kept.combat(),
            Some(Combat {
                aim: None,
                ..far.combat().unwrap()
            })
        );

        let bare = at(1.0, 2.0);
        assert_eq!(sanitize(bare), bare);
    }
}
