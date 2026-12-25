// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Moving an entity in this game: put somewhere, or walked (run, sprinted) after a pose the way
//! the stand-ins and the copies of shared peds another game simulates are moved.

use std::time::{Duration, Instant};

use romevi_session::{Action, Gait, Transform, action};
use serde_json::{Value, json};

use crate::game::{Game, native};

/// Farther than this from where it should be, a standing stand-in is put there.
pub(crate) const SNAP_DISTANCE: f32 = 3.0;
/// A moving stand-in is put there only farther than [`SNAP_DISTANCE`] plus this many seconds of
/// its speed: a walking task starts from standing and is given anew every [`TASK_EVERY`], so a
/// copy that sets off running is a few metres behind for a moment, and putting it there would
/// show as a jump.
const SNAP_ALLOWANCE: f32 = 0.5;
/// The farthest a moving stand-in may be from its place before it is put there, in metres:
/// beyond this a walk would take too long to catch up.
pub(crate) const SNAP_DISTANCE_MOVING: f32 = 6.0;
/// How quickly a standing stand-in turns towards the heading it should have: the time, in
/// seconds, in which it turns about two thirds of the way (its turn is smoothed over this).
const TURN_SMOOTHING: f32 = 0.1;
/// A standing stand-in this near (degrees) its heading is not turned.
const TURN_STEADY: f32 = 1.0;
/// Degrees in a full turn and in half of one.
const FULL_TURN: f32 = 360.0;
const HALF_TURN: f32 = 180.0;

/// How often a walking stand-in is given a new task.
pub(crate) const TASK_EVERY: Duration = Duration::from_millis(250);

/// How far ahead (along their velocity) a walking stand-in is sent.
const LEAD: f32 = 0.25;
/// A still ped this near its place, in metres, only turns.
const NEAR_ENOUGH: f32 = 0.5;
/// The walking tasks' move speeds (`moveBlendSpeedY`) for a walk, a run and a sprint.
const WALK_SPEED: f32 = 1.0;
const RUN_SPEED: f32 = 2.0;
const SPRINT_SPEED: f32 = 3.0;
/// The walking tasks' `targetRadius`, in metres.
const TARGET_RADIUS: f32 = 0.25;
/// `TASK_GO_STRAIGHT_TO_COORD`'s time in ms: none.
const NO_TIME_LIMIT: i32 = -1;

/// What a stand-in is told this frame.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Move {
    /// Put there at once.
    Snap { at: [f32; 3], heading: f32 },
    /// Walk (run, sprint) there.
    Walk {
        to: [f32; 3],
        speed: f32,
        heading: f32,
    },
    /// Walk there aiming at a point.
    Aim { to: [f32; 3], at: [f32; 3] },
    /// Stand and face this way.
    Face { heading: f32 },
    /// Keep the task it has.
    Hold,
}

pub(crate) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// How far a stand-in moving at `velocity` may be from its place before it is put there:
/// [`SNAP_DISTANCE`] standing, more as it moves faster, at most [`SNAP_DISTANCE_MOVING`].
pub(crate) fn snap_distance(velocity: [f32; 3]) -> f32 {
    let speed = velocity[0].hypot(velocity[1]);
    (SNAP_DISTANCE + speed * SNAP_ALLOWANCE).min(SNAP_DISTANCE_MOVING)
}

/// What a stand-in on foot at `current`, facing `facing` (degrees, when known), is told to
/// follow `target`; `since` is how long ago it was last given a task.
pub(crate) fn plan(
    (current, facing): ([f32; 3], Option<f32>),
    target: &Transform,
    since: Option<Duration>,
) -> Move {
    let at = target.position();
    let heading = target.heading().to_degrees();
    let motion = target.action();
    let velocity = motion.velocity;
    if distance(current, at) > snap_distance(velocity) {
        return Move::Snap { at, heading };
    }
    if motion.gait == Gait::Still
        && distance(current, at) < NEAR_ENOUGH
        && !motion.has(action::AIMING)
    {
        return face(facing, heading, since);
    }
    if since.is_some_and(|since| since < TASK_EVERY) {
        return Move::Hold;
    }
    let to = [
        at[0] + velocity[0] * LEAD,
        at[1] + velocity[1] * LEAD,
        at[2] + velocity[2] * LEAD,
    ];
    if motion.has(action::AIMING)
        && let Some(aim) = target.combat().and_then(|combat| combat.aim)
    {
        return Move::Aim { to, at: aim };
    }
    let speed = match motion.gait {
        Gait::Still | Gait::Walk => WALK_SPEED,
        Gait::Run => RUN_SPEED,
        Gait::Sprint => SPRINT_SPEED,
    };
    Move::Walk { to, speed, heading }
}

/// A standing stand-in facing `facing` turned towards `heading` (degrees), smoothed over
/// [`TURN_SMOOTHING`] by the time `since` it was last turned: every frame, so it turns as
/// smoothly as the heading drawn; not at all once it is within [`TURN_STEADY`].
fn face(facing: Option<f32>, heading: f32, since: Option<Duration>) -> Move {
    let Some(facing) = facing else {
        return Move::Face { heading };
    };
    let off = (heading - facing + HALF_TURN).rem_euclid(FULL_TURN) - HALF_TURN;
    if off.abs() <= TURN_STEADY {
        return Move::Hold;
    }
    let Some(since) = since else {
        return Move::Face { heading };
    };
    let share = 1.0 - (-since.as_secs_f32() / TURN_SMOOTHING).exp();
    Move::Face {
        heading: (facing + off * share).rem_euclid(FULL_TURN),
    }
}

pub(crate) fn vector(v: [f32; 3]) -> Value {
    json!({"x": v[0], "y": v[1], "z": v[2]})
}

pub(crate) fn put(game: &Game, entity: &Value, at: [f32; 3], heading: f32) {
    game.run(
        native!("SET_ENTITY_COORDS_NO_OFFSET"),
        &[
            entity.clone(),
            vector(at),
            json!(false),
            json!(false),
            json!(false),
            json!(0.0),
        ],
    );
    game.run(
        native!("SET_ENTITY_HEADING"),
        &[entity.clone(), json!(heading)],
    );
}

/// Whether the game has `ped` limp (ragdolling): such a ped is never moved, seated, put or has
/// its ragdoll switched off, because the game crashes when a limp ped's ragdoll is ended from
/// a script while the game's own workers still use it; it gets up by itself.
pub(crate) fn limp(game: &Game, ped: &Value) -> bool {
    game.bool(native!("IS_PED_RAGDOLL"), std::slice::from_ref(ped))
}

/// Move a ped this game does not simulate toward `pose` the way a stand-in on foot is moved:
/// put there when far ([`snap_distance`]), otherwise walked (run, sprint) there with the gait
/// `pose` has, given a new task at most every [`TASK_EVERY`] (`tasked`: when it last had one),
/// or, standing, turned smoothly towards its heading. Player stand-ins and copies of shared peds
/// another game simulates both move this way. Where the game had it and what it was told, for
/// the log and the flight recorder.
pub(crate) fn walk(
    game: &Game,
    ped: &Value,
    tasked: &mut Option<Instant>,
    pose: &Transform,
) -> Walked {
    let read = game.vector(native!("GET_ENTITY_COORDS"), &[ped.clone(), json!(true)]);
    let current = read.unwrap_or([f32::MAX; 3]);
    let facing = game.float(native!("GET_ENTITY_HEADING"), std::slice::from_ref(ped));
    let since = tasked.map(|at| at.elapsed());
    let told = plan((current, facing), pose, since);
    match &told {
        Move::Hold => {}
        Move::Snap { at, heading } => {
            put(game, ped, *at, *heading);
            *tasked = None;
        }
        Move::Face { heading } => {
            game.run(
                native!("SET_ENTITY_HEADING"),
                &[ped.clone(), json!(heading)],
            );
            *tasked = Some(Instant::now());
        }
        Move::Walk { to, speed, heading } => {
            game.run(
                native!("TASK_GO_STRAIGHT_TO_COORD"),
                &go_straight(ped, *to, *speed, *heading),
            );
            *tasked = Some(Instant::now());
        }
        Move::Aim { to, at } => {
            game.run(
                native!("TASK_GO_TO_COORD_WHILE_AIMING_AT_COORD"),
                &[
                    ped.clone(),
                    vector(*to),
                    vector(*at),
                    json!(TARGET_RADIUS),
                    json!(0.0),
                    json!(0),
                    json!(1),
                    json!(0),
                    Value::Null,
                ],
            );
            *tasked = Some(Instant::now());
        }
    }
    Walked {
        at: read,
        told: told.word(),
        snapped: matches!(told, Move::Snap { .. }),
    }
}

/// The arguments of `TASK_GO_STRAIGHT_TO_COORD`. After the ped it takes one block with its fields four
/// bytes apart (docs/design/NATIVES-TRACED.md), so a cell holds two of them: the speed and the time in
/// ms, a flag and the radius, the heading to end with in radians and the start of an entity to face;
/// the rest of that entity and a place to face are left empty, so the heading counts.
fn go_straight(ped: &Value, to: [f32; 3], speed: f32, heading: f32) -> [Value; 9] {
    let cell = |low: u32, high: u32| json!(u64::from(low) | u64::from(high) << u32::BITS);
    [
        ped.clone(),
        vector(to),
        cell(speed.to_bits(), NO_TIME_LIMIT as u32),
        cell(0, TARGET_RADIUS.to_bits()),
        cell(heading.to_radians().to_bits(), 0),
        cell(0, 0),
        cell(0, 0),
        cell(0, 0),
        vector([0.0; 3]),
    ]
}

/// What [`walk`] did: where the game had the ped before, what it was told (none when it keeps
/// its task), and whether it was put there because it was too far.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Walked {
    pub at: Option<[f32; 3]>,
    pub told: Option<&'static str>,
    pub snapped: bool,
}

impl Move {
    /// What a stand-in was told, in a word for the log (none: it keeps its task).
    fn word(&self) -> Option<&'static str> {
        match self {
            Move::Snap { .. } => Some("put"),
            Move::Walk { .. } => Some("walk"),
            Move::Aim { .. } => Some("aim"),
            Move::Face { .. } => Some("face"),
            Move::Hold => None,
        }
    }
}

/// The gait a ped moving at `velocity` (metres a second) has, by its speed over the ground.
pub(crate) fn gait_of(velocity: [f32; 3]) -> Gait {
    Gait::of_velocity(velocity)
}

/// A shared ped's interpolated place, heading (degrees) and velocity as the pose [`walk`]
/// follows; none for a place the motion format refuses.
pub(crate) fn pose_of(at: [f32; 3], heading: f32, velocity: [f32; 3]) -> Option<Transform> {
    Transform::new(at, heading.to_radians())
        .ok()?
        .with_action(Action {
            velocity,
            gait: gait_of(velocity),
            flags: 0,
        })
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::Combat;

    #[test]
    fn a_walk_is_laid_out_as_the_native_reads_it() {
        const TARGET: [f32; 3] = [1.0, 2.0, 3.0];
        let native = romevi_natives::table()
            .find("TASK_GO_STRAIGHT_TO_COORD")
            .unwrap();
        let ped = json!("000000000000000A000000000000000B");
        let mut scratch = romevi_natives::Scratch::heap(romevi_natives::SCRATCH_BYTES);
        let args = go_straight(&ped, TARGET, RUN_SPEED, HALF_TURN);
        let call = romevi_natives::marshal(native, &args, &mut scratch).expect("laid out");
        // After the ped's two cells, the block the native copies, as its 4-byte fields.
        let fields: Vec<u32> = call.cells()[2..]
            .iter()
            .flat_map(|cell| [*cell as u32, (*cell >> u32::BITS) as u32])
            .collect();
        assert_eq!(fields.len(), 20, "80 bytes");
        let floats: Vec<f32> = fields.iter().map(|&field| f32::from_bits(field)).collect();
        assert_eq!(floats[..3], TARGET);
        assert_eq!(floats[4], RUN_SPEED);
        assert_eq!(fields[5] as i32, NO_TIME_LIMIT);
        assert_eq!(fields[6], 0);
        assert_eq!(floats[7], TARGET_RADIUS);
        assert_eq!(floats[8], std::f32::consts::PI);
        // No entity and no place to face: the heading counts.
        assert!(fields[9..].iter().all(|&field| field == 0));
    }

    fn at(x: f32, gait: Gait, flags: u16) -> Transform {
        Transform::new([x, 0.0, 0.0], std::f32::consts::FRAC_PI_2)
            .unwrap()
            .with_action(Action {
                velocity: [4.0, 0.0, 0.0],
                gait,
                flags,
            })
            .unwrap()
    }

    #[test]
    fn stand_ins_walk_near_their_target_and_jump_to_it_when_far() {
        let target = at(1.0, Gait::Run, 0);
        assert_eq!(
            plan(([0.0; 3], None), &target, None),
            Move::Walk {
                to: [2.0, 0.0, 0.0],
                speed: 2.0,
                heading: 90.0
            }
        );
        // A task is not given again sooner than every TASK_EVERY.
        assert_eq!(
            plan(([0.0; 3], None), &target, Some(Duration::from_millis(100))),
            Move::Hold
        );
        // Far away: put there, whatever the last task.
        assert_eq!(
            plan(([10.0, 0.0, 0.0], None), &target, Some(Duration::ZERO)),
            Move::Snap {
                at: [1.0, 0.0, 0.0],
                heading: 90.0
            }
        );
        // Standing on the spot: only turned.
        assert_eq!(
            plan(([1.1, 0.0, 0.0], None), &at(1.0, Gait::Still, 0), None),
            Move::Face { heading: 90.0 }
        );
    }

    #[test]
    fn a_running_stand_in_may_lag_further_before_it_is_put_in_place() {
        assert_eq!(snap_distance([0.0; 3]), SNAP_DISTANCE);
        assert_eq!(
            snap_distance([0.0, 0.0, -9.0]),
            SNAP_DISTANCE,
            "falling is not running"
        );
        assert!((snap_distance([4.0, 0.0, 0.0]) - 5.0).abs() < 1e-6);
        assert_eq!(snap_distance([9.0, 0.0, 0.0]), SNAP_DISTANCE_MOVING);
        // 4 m behind a runner: walked on; behind one standing: put there.
        let runner = at(4.0, Gait::Run, 0);
        assert!(matches!(
            plan(([0.0; 3], None), &runner, None),
            Move::Walk { .. }
        ));
        let still = Transform::new([4.0, 0.0, 0.0], 0.0).unwrap();
        assert!(matches!(
            plan(([0.0; 3], None), &still, None),
            Move::Snap { .. }
        ));
    }

    #[test]
    fn a_standing_stand_in_turns_smoothly_and_rests_once_facing() {
        let target = at(1.0, Gait::Still, 0);
        let near = ([1.1, 0.0, 0.0], Some(0.0));
        // Turned by the time since its last turn: after one time constant, about 63 % of the
        // 90 degrees; every frame, whatever the task's interval.
        let Move::Face { heading } = plan(near, &target, Some(Duration::from_millis(100))) else {
            panic!("a standing stand-in turns");
        };
        assert!(
            (heading - 90.0 * (1.0 - (-1.0f32).exp())).abs() < 1e-3,
            "{heading}"
        );
        let Move::Face { heading: small } = plan(near, &target, Some(Duration::from_millis(16)))
        else {
            panic!("turned every frame");
        };
        assert!(small > 0.0 && small < heading, "{small}");
        // The short way round: from 350 towards 10 goes through 0.
        let north = Transform::new([1.0, 0.0, 0.0], 10f32.to_radians())
            .unwrap()
            .with_action(Action::default())
            .unwrap();
        let Move::Face { heading: across } = plan(
            ([1.0, 0.0, 0.0], Some(350.0)),
            &north,
            Some(Duration::from_millis(100)),
        ) else {
            panic!("turned");
        };
        assert!(!(10.0..350.0).contains(&across), "{across}");
        // Facing it already: left alone.
        assert_eq!(
            plan(([1.1, 0.0, 0.0], Some(90.5)), &target, Some(Duration::ZERO)),
            Move::Hold
        );
    }

    #[test]
    fn copies_of_peds_walk_with_the_gait_their_speed_gives() {
        assert_eq!(
            gait_of([0.1, 0.0, -3.0]),
            Gait::Still,
            "falling is not walking"
        );
        assert_eq!(gait_of([1.2, 0.5, 0.0]), Gait::Walk);
        assert_eq!(gait_of([0.0, 4.0, 0.0]), Gait::Run);
        assert_eq!(gait_of([6.0, 0.0, 0.0]), Gait::Sprint);
        // A walking copy near where it is drawn is walked there, a little ahead.
        let pose = pose_of([1.0, 0.0, 0.0], 90.0, [1.0, 0.0, 0.0]).unwrap();
        assert_eq!(
            plan(([0.0; 3], None), &pose, None),
            Move::Walk {
                to: [1.25, 0.0, 0.0],
                speed: 1.0,
                heading: 90.0
            }
        );
        // Far from it, it is put there.
        assert!(matches!(
            plan(([20.0, 0.0, 0.0], None), &pose, None),
            Move::Snap { .. }
        ));
        assert!(pose_of([f32::NAN, 0.0, 0.0], 0.0, [0.0; 3]).is_none());
    }

    #[test]
    fn aiming_players_walk_while_aiming() {
        let target = at(1.0, Gait::Walk, action::AIMING)
            .with_combat(Some(Combat {
                weapon: 1,
                health: 200,
                max_health: 200,
                aim: Some([5.0, 5.0, 0.0]),
            }))
            .unwrap();
        assert_eq!(
            plan(([0.0; 3], None), &target, None),
            Move::Aim {
                to: [2.0, 0.0, 0.0],
                at: [5.0, 5.0, 0.0]
            }
        );
    }
}
