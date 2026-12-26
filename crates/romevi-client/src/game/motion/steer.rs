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
//! A ped has a stride of its own: told to stand after a sprint it runs on for a second, up to 2 m
//! (seen in the game, 25 December 2026). So each step is made from where the ped was held last,
//! not from where its stride took it since: what it strays is one frame's worth and never adds up.
//!
//! **Height.** On the ground the game puts the feet on the ground itself, a few centimetres from
//! where its player's game had them; setting the sent height made a walking ped go up and down
//! between the two. So that steady difference is learned ([`Kept::ground`]) and left alone, and only
//! what goes past it is brought back, smoothly: a ped brought along hardly falls (its height is
//! written each frame), and hung in the air behind a step (seen in the game, 26 December 2026).
//! On a slope or stairs its height is its player's, with that difference.
//! More than [`STEP`] off, or its player not on their feet ([`AFLOAT`]), its height is the pose's.
//!
//! Standing, the ped is told once to stand. It is not walked the last steps and turned at the
//! same time: the task and the turn work against each other, and the ped circles its place. One
//! that gets faster again after it was told, or does not slow down ([`Stop`]), is stopped outright: held where its player
//! stands, the game's own stop sometimes runs against that, up to 10 m/s, and trembles by 20 cm for
//! two seconds, or leaps up to a metre in every sixth frame (measured in the game, 26 December
//! 2026). A
//! turn begins past [`TURN_BEGINS`] and goes on to [`TURN_ENDS`], so a heading that wobbles
//! does not turn it. Headings are radians, as the game's natives give and take them.

use std::f32::consts::{PI, TAU};
use std::time::{Duration, Instant};

use romevi_session::{Gait, Transform, action};

/// Farther than this from its place, in metres, a ped is put there at once.
pub(crate) const PUT_DISTANCE: f32 = 6.0;
/// Nearer than this, in metres, it is not moved.
const NEAR_ENOUGH: f32 = 0.02;
/// A ped on the ground this much (metres) higher or lower than its player is on another ground.
const STEP: f32 = 0.35;
/// The most (metres) the ground of two games is taken to differ by for good, and how long two
/// thirds of a difference take to be learned, in seconds: longer than a step takes.
const GROUND_DIFFERS: f32 = 0.1;
const GROUND_LEARNED: f32 = 1.0;
/// It is learned only where the ground rises less than this, in metres a metre: on a slope the
/// ped, a frame behind its player, is lower or higher for that alone.
const LEVEL: f32 = 0.05;
/// Past the difference learned by more than this, in metres, a ped on level ground is brought back
/// to it (on a slope or stairs always)...
const HEIGHT_OFF: f32 = 0.04;
/// ...smoothed over this many seconds.
const HEIGHT_SETTLES: f32 = 0.1;
/// What a player does off their feet: the ground says nothing of their height.
const AFLOAT: u16 =
    action::JUMPING | action::IN_AIR | action::SWIMMING | action::CLIMBING | action::RAGDOLL;
/// Slower than this over the ground, in metres a second, its player stands.
const STANDS: f32 = 0.2;
/// A gap up to what its player goes in this many frames, and this many metres, is closed at
/// once: the pose's own step.
const OWN_STEPS: f32 = 1.5;
const OWN_STEP: f32 = 0.1;
/// A longer gap is closed this much faster than its player moves, in metres a second.
const CATCH_UP: f32 = 4.0;
/// A standing ped's own speed, smoothed over this many seconds, is looked at from this long after
/// its player stopped...
const STOP_SMOOTHED: f32 = 0.1;
const STOP_BEGINS: Duration = Duration::from_millis(150);
/// ...and one that got this much faster (metres a second) than it was since does not stop by itself.
/// The game's stops that end by themselves gained up to 1.0 in the recordings, the others 1.7 to 6.
const STOP_GAINS: f32 = 1.5;
/// Nor does one that this many seconds after is still this fast (metres a second), or later faster
/// than what goes down from there by as much a second, to the least. On level ground the others
/// were at 1.4 at most after a second and still after 1.64, those that fail at 2.3 to 10.
const STOP_ENDS: f32 = 1.0;
const STOP_OVER: f32 = 2.0;
const STOP_OVER_LEAST: f32 = 0.5;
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
    /// Stand at once, whatever its legs do: it does not stop by itself.
    Halt,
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
    /// Where it was held then, and the way it was turned if a turn is under way.
    place: [f32; 3],
    heading: Option<f32>,
    /// How much higher it stands on its feet here than its player there, as learned.
    ground: f32,
    /// The task it was given last, and when; none when something else moved it since.
    task: Option<(Task, Instant)>,
    turning: bool,
    /// Its stop, while its player stands.
    stop: Option<Stop>,
}

/// How a ped whose player stands comes to a stop.
#[derive(Clone, Copy, Debug)]
struct Stop {
    since: Instant,
    /// How fast it goes by itself (metres a second), and the least of it so far.
    speed: f32,
    least: f32,
}

impl Stop {
    /// The stop a frame of `dt` seconds later, in which the ped went `went` metres by itself.
    fn after(before: Option<Self>, went: f32, (dt, now): (f32, Instant)) -> Self {
        let speed = went / dt.max(f32::EPSILON);
        let Some(Self {
            since,
            speed: was,
            least,
        }) = before
        else {
            return Self {
                since: now,
                speed,
                least: f32::MAX,
            };
        };
        let speed = was + (speed - was) * share(dt, STOP_SMOOTHED);
        let begun = now.saturating_duration_since(since) >= STOP_BEGINS;
        Self {
            since,
            speed,
            least: if begun { least.min(speed) } else { least },
        }
    }

    /// Whether at `now` it gets faster instead, or goes on for too long.
    fn fails(&self, now: Instant) -> bool {
        let after = now.saturating_duration_since(self.since).as_secs_f32() - STOP_ENDS;
        let most = (STOP_OVER * (1.0 - after)).max(STOP_OVER_LEAST);
        self.speed > self.least + STOP_GAINS || after >= 0.0 && self.speed > most
    }
}

/// The stop of a ped that is at `at` a frame of `dt` seconds after `before`, if it was told to
/// stand; or, when it fails, that it is stopped outright.
fn stopping(
    before: Option<Kept>,
    at: [f32; 3],
    (dt, now): (f32, Instant),
) -> (Option<Task>, Option<Stop>) {
    let Some(kept) = before else {
        return (None, None);
    };
    let Some((Task::Stand | Task::Halt, _)) = kept.task else {
        return (None, None);
    };
    let went = (at[0] - kept.place[0]).hypot(at[1] - kept.place[1]);
    let stop = Stop::after(kept.stop, went, (dt, now));
    if stop.fails(now) {
        (Some(Task::Halt), None)
    } else {
        (None, Some(stop))
    }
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

/// Whether the player of `pose` stands or goes over level ground.
fn on_level(pose: &Transform) -> bool {
    let [x, y, z] = pose.action().velocity;
    stands(pose) || z.abs() <= x.hypot(y) * LEVEL
}

/// Whether the height of a ped at `at` is the game's to find: it walks on the ground its player
/// walks on. `acting`: an act of its player's moves its body.
fn grounded(at: [f32; 3], pose: &Transform, acting: bool) -> bool {
    !acting && !pose.action().has(AFLOAT) && (at[2] - pose.position()[2]).abs() <= STEP
}

/// What share of a `gap` (metres) a ped following `pose` closes in a frame of `dt` seconds.
fn closing(gap: f32, pose: &Transform, dt: f32) -> f32 {
    let [x, y, z] = pose.action().velocity;
    let speed = x.hypot(y).hypot(z);
    if speed < STANDS {
        share(dt, SETTLES)
    } else if gap <= speed * dt * OWN_STEPS + OWN_STEP {
        1.0
    } else {
        ((speed + CATCH_UP) * dt / gap).min(1.0)
    }
}

/// Where a ped at `at`, last held at `held`, is brought in a frame of `dt` seconds, following
/// `pose`; none when it is there. On its feet (`ground`: how much higher it stands here) its height
/// is its own, with what the ground its player goes over rises on the way it is brought, and
/// brought back when it is off.
fn brought(
    at: [f32; 3],
    held: [f32; 3],
    pose: &Transform,
    ground: Option<f32>,
    dt: f32,
) -> Option<[f32; 3]> {
    let wanted = pose.position();
    let Some(ground) = ground else {
        if super::distance(at, wanted) <= NEAR_ENOUGH {
            return None;
        }
        let part = closing(super::distance(held, wanted), pose, dt);
        return Some(std::array::from_fn(|k| {
            held[k] + (wanted[k] - held[k]) * part
        }));
    };
    let level = |from: [f32; 3], to: [f32; 3]| (to[0] - from[0]).hypot(to[1] - from[1]);
    let off_ground = |height: f32| height - wanted[2] - ground;
    let left_alone = if on_level(pose) { HEIGHT_OFF } else { 0.0 };
    if level(at, wanted) <= NEAR_ENOUGH && off_ground(at[2]).abs() <= left_alone {
        return None;
    }
    let part = closing(level(held, wanted), pose, dt);
    let [x, y] = [0, 1].map(|k| held[k] + (wanted[k] - held[k]) * part);
    let [vx, vy, vz] = pose.action().velocity;
    let over_ground = vx * vx + vy * vy;
    let rise = if stands(pose) {
        0.0
    } else {
        ((x - at[0]) * vx + (y - at[1]) * vy) / over_ground * vz
    };
    let height = at[2] + rise.clamp(-STEP, STEP);
    let off = off_ground(height);
    let back = if off.abs() > left_alone {
        // On a slope also what its player rose or sank: its legs do not take it up or down.
        let most = off.abs() * share(dt, HEIGHT_SETTLES) + vz.abs() * dt;
        off.clamp(-most, most)
    } else {
        0.0
    };
    Some([x, y, height - back])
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
        (Task::Stand | Task::Halt, Task::Stand) => false,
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
    let held = before.map_or(at, |kept| kept.place);
    let on_feet = grounded(at, pose, acting);
    let mut ground = before.map_or(0.0, |kept| kept.ground);
    if on_feet && on_level(pose) {
        let higher = at[2] - pose.position()[2];
        ground += (higher - ground) * share(dt, GROUND_LEARNED);
        ground = ground.clamp(-GROUND_DIFFERS, GROUND_DIFFERS);
    }
    let mut step = Step {
        place: brought(at, held, pose, on_feet.then_some(ground), dt).filter(|_| dt > 0.0),
        ..Step::default()
    };
    let mut keeps = Kept {
        frame: now,
        place: step.place.unwrap_or(at),
        heading: None,
        ground,
        task: None,
        turning: false,
        stop: None,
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
            // From where it was turned to last, as its place.
            let from = before.and_then(|kept| kept.heading).or(facing);
            let off = from.map_or(0.0, |from| turn(from, pose.heading()));
            let by = off * (share(dt, TURNS) - 1.0);
            step.heading = Some((pose.heading() + by).rem_euclid(TAU));
            keeps.heading = step.heading;
        }
        let given = before.and_then(|kept| kept.task);
        step.task = task(pose, given, now);
        if step.task.is_none() {
            (step.task, keeps.stop) = stopping(before, at, (dt, now));
        }
        keeps.task = step.task.map(|task| (task, now)).or(given);
    }
    *kept = Some(keeps);
    step
}

#[cfg(test)]
#[path = "steer_tests.rs"]
mod tests;
