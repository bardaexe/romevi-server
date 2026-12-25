// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How a ped of this game is moved after a pose, without the game: where it is put this frame,
//! which way it is turned and which task it is given.
//!
//! The pose is already smooth (`romevi_session::remote`), so the ped is held to it: every frame
//! it is brought to the pose's place, and the walking task only moves its legs. Left to the task
//! alone a ped starts from standing and runs no faster than its player, so it stays metres behind
//! and has to be put in place again and again. A gap too long for one frame (something held the
//! ped, or its player acted) is caught up at a bounded speed; only one past [`PUT_DISTANCE`] is
//! a jump.
//!
//! Standing, the ped is told once to stand. It is not walked the last steps and turned at the
//! same time: the task and the turn work against each other, and the ped circles its place. A
//! turn begins past [`TURN_BEGINS`] and goes on to [`TURN_ENDS`], so a heading that wobbles
//! does not turn it. Headings are radians, as the game's natives give and take them.

use std::f32::consts::{PI, TAU};
use std::time::{Duration, Instant};

use romevi_session::{Gait, Transform, action};

/// Farther than this from its place, in metres, a ped is put there at once.
pub(crate) const PUT_DISTANCE: f32 = 6.0;
/// Nearer than this, in metres, it is not moved.
const NEAR_ENOUGH: f32 = 0.02;
/// Slower than this over the ground, in metres a second, its player stands.
const STANDS: f32 = 0.2;
/// A gap up to what its player goes in this many frames, and this many metres, is closed at
/// once: the pose's own step.
const OWN_STEPS: f32 = 1.5;
const OWN_STEP: f32 = 0.1;
/// A longer gap is closed this much faster than its player moves, in metres a second.
const CATCH_UP: f32 = 4.0;
/// A standing ped is brought to its place smoothed over this many seconds.
const SETTLES: f32 = 0.1;
/// A turn is smoothed over this many seconds: two thirds of the way in it.
const TURNS: f32 = 0.08;
/// A turn begins when the ped faces this far from its heading, and ends this near it (radians:
/// 3 degrees and half a degree).
const TURN_BEGINS: f32 = 0.052;
const TURN_ENDS: f32 = 0.009;
/// The longest frame reckoned with, in seconds: after a hitch the ped does not leap.
const LONGEST_FRAME: f32 = 0.25;

/// How far ahead along its velocity, in seconds, a walking ped is sent: past where the task
/// begins to slow before it is given anew.
const LEAD: f32 = 2.0;
/// A walking task is given anew this often at most, when its player turned or changed gait...
pub(crate) const TASK_EVERY: Duration = Duration::from_millis(250);
/// ...and this often at least.
const TASK_AGAIN: Duration = Duration::from_secs(1);
/// The way changed when it is this far (radians, about 8 degrees) from the task's.
const NEW_WAY: f32 = 0.14;

/// The walking tasks' move speeds (`moveBlendSpeedY`) for a walk, a run and a sprint.
const WALK_SPEED: f32 = 1.0;
const RUN_SPEED: f32 = 2.0;
const SPRINT_SPEED: f32 = 3.0;

/// A task a followed ped is given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Task {
    /// Stand where it is.
    Stand,
    /// Walk (run, sprint) there, facing `heading` at the end.
    Walk {
        to: [f32; 3],
        speed: f32,
        heading: f32,
    },
    /// Walk there aiming at a point.
    Aim { to: [f32; 3], at: [f32; 3] },
}

/// What a followed ped is told this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Step {
    /// Where it is brought.
    pub place: Option<[f32; 3]>,
    /// The way it is turned.
    pub heading: Option<f32>,
    pub task: Option<Task>,
    /// It is put there by force: too far to catch up.
    pub put: bool,
}

/// What is kept of a followed ped between frames.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Kept {
    frame: Instant,
    /// The task it was given last, and when; none when something else moved it since.
    task: Option<(Task, Instant)>,
    turning: bool,
}

/// How far `to` is from `from`, the short way round, in radians.
fn turn(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

/// The share of a gap closed in `dt` seconds when it is smoothed over `over`.
fn share(dt: f32, over: f32) -> f32 {
    1.0 - (-dt / over).exp()
}

/// Whether the player of `pose` stands.
fn stands(pose: &Transform) -> bool {
    let motion = pose.action();
    motion.velocity[0].hypot(motion.velocity[1]) < STANDS
}

/// Where a ped at `at` is brought in a frame of `dt` seconds, following `pose`; none when it is
/// there.
fn brought(at: [f32; 3], pose: &Transform, dt: f32) -> Option<[f32; 3]> {
    let wanted = pose.position();
    let gap = super::distance(at, wanted);
    if gap <= NEAR_ENOUGH {
        return None;
    }
    let [x, y, z] = pose.action().velocity;
    let speed = x.hypot(y).hypot(z);
    let part = if stands(pose) && speed < STANDS {
        share(dt, SETTLES)
    } else if gap <= speed * dt * OWN_STEPS + OWN_STEP {
        1.0
    } else {
        ((speed + CATCH_UP) * dt / gap).min(1.0)
    };
    Some(std::array::from_fn(|k| at[k] + (wanted[k] - at[k]) * part))
}

/// The task for following `pose`, when it is time to give one.
fn task(pose: &Transform, given: Option<(Task, Instant)>, now: Instant) -> Option<Task> {
    let motion = pose.action();
    let [x, y, _] = motion.velocity;
    let at = pose.position();
    let to = [at[0] + x * LEAD, at[1] + y * LEAD, at[2]];
    let aim = pose
        .combat()
        .and_then(|combat| combat.aim)
        .filter(|_| motion.has(action::AIMING));
    let wanted = match aim {
        Some(aim) if stands(pose) => Task::Aim { to: at, at: aim },
        Some(aim) => Task::Aim { to, at: aim },
        None if stands(pose) => Task::Stand,
        None => Task::Walk {
            to,
            speed: match motion.gait {
                Gait::Still | Gait::Walk => WALK_SPEED,
                Gait::Run => RUN_SPEED,
                Gait::Sprint => SPRINT_SPEED,
            },
            heading: pose.heading(),
        },
    };
    let Some((before, when)) = given else {
        return Some(wanted);
    };
    let since = now.saturating_duration_since(when);
    let due = match (before, wanted) {
        (Task::Stand, Task::Stand) => false,
        (Task::Aim { .. }, Task::Aim { .. }) => since >= TASK_EVERY,
        (
            Task::Walk {
                speed: was,
                heading: faced,
                ..
            },
            Task::Walk { speed, heading, .. },
        ) => {
            let changed = was != speed || turn(faced, heading).abs() > NEW_WAY;
            since >= if changed { TASK_EVERY } else { TASK_AGAIN }
        }
        _ => true,
    };
    due.then_some(wanted)
}

/// What a ped at `at`, facing `facing` (when known), is told at `now` to follow `pose`; `kept`
/// is what is kept of it (none: something else had it). With `acting` an act of its player's
/// moves its body: it is brought along, and neither turned nor given a task.
pub(crate) fn follow(
    (at, facing): ([f32; 3], Option<f32>),
    pose: &Transform,
    kept: &mut Option<Kept>,
    acting: bool,
    now: Instant,
) -> Step {
    let before = kept.take();
    let dt = before.map_or(0.0, |kept| {
        now.saturating_duration_since(kept.frame)
            .as_secs_f32()
            .min(LONGEST_FRAME)
    });
    if super::distance(at, pose.position()) > PUT_DISTANCE {
        return Step {
            place: Some(pose.position()),
            heading: Some(pose.heading()),
            task: None,
            put: true,
        };
    }
    let mut step = Step {
        place: brought(at, pose, dt).filter(|_| dt > 0.0),
        ..Step::default()
    };
    let mut keeps = Kept {
        frame: now,
        task: None,
        turning: false,
    };
    if !acting {
        let off = facing.map(|facing| turn(facing, pose.heading()));
        let ends = if before.is_some_and(|kept| kept.turning) {
            TURN_ENDS
        } else {
            TURN_BEGINS
        };
        keeps.turning = off.is_none_or(|off| off.abs() > ends);
        if keeps.turning {
            let by = off.unwrap_or(0.0) * (share(dt, TURNS) - 1.0);
            step.heading = Some((pose.heading() + by).rem_euclid(TAU));
        }
        let given = before.and_then(|kept| kept.task);
        step.task = task(pose, given, now);
        keeps.task = step.task.map(|task| (task, now)).or(given);
    }
    *kept = Some(keeps);
    step
}

#[cfg(test)]
#[path = "steer_tests.rs"]
mod tests;
