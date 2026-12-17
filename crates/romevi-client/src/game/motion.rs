// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Moving an entity in this game: put somewhere, or walked (run, sprinted) after a pose the way
//! the stand-ins and the copies of shared peds another game simulates are moved.

use std::time::{Duration, Instant};

use romevi_session::{Action, Gait, Transform, action};
use serde_json::{Value, json};

use crate::game::{Game, native};

/// Farther than this from where it should be, a stand-in is put there.
pub(crate) const SNAP_DISTANCE: f32 = 3.0;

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
/// `TASK_GO_STRAIGHT_TO_COORD`'s `timeBeforeTeleport`: never.
const NEVER_TELEPORT: i32 = -1;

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

/// What a stand-in on foot at `current` is told to follow `target`; `since` is how long ago it
/// was last given a task.
pub(crate) fn plan(current: [f32; 3], target: &Transform, since: Option<Duration>) -> Move {
    let at = target.position();
    let heading = target.heading().to_degrees();
    if distance(current, at) > SNAP_DISTANCE {
        return Move::Snap { at, heading };
    }
    if since.is_some_and(|since| since < TASK_EVERY) {
        return Move::Hold;
    }
    let motion = target.action();
    let velocity = motion.velocity;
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
        Gait::Still if distance(current, at) < NEAR_ENOUGH => return Move::Face { heading },
        Gait::Still | Gait::Walk => WALK_SPEED,
        Gait::Run => RUN_SPEED,
        Gait::Sprint => SPRINT_SPEED,
    };
    Move::Walk { to, speed, heading }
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

/// Move a ped this game does not simulate toward `pose` the way a stand-in on foot is moved:
/// put there when far, otherwise walked (run, sprint) there with the gait `pose` has, given a
/// new task at most every [`TASK_EVERY`] (`tasked`: when it last had one). Player stand-ins and
/// copies of shared peds another game simulates both move this way. Where the game had it and
/// what it was told, for the log and the flight recorder.
pub(crate) fn walk(
    game: &Game,
    ped: &Value,
    tasked: &mut Option<Instant>,
    pose: &Transform,
) -> Walked {
    let read = game.vector(native!("GET_ENTITY_COORDS"), &[ped.clone(), json!(true)]);
    let current = read.unwrap_or([f32::MAX; 3]);
    let since = tasked.map(|at| at.elapsed());
    let told = plan(current, pose, since);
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
                &[
                    ped.clone(),
                    json!(to[0]),
                    json!(to[1]),
                    json!(to[2]),
                    json!(speed),
                    Value::Null,
                    json!(NEVER_TELEPORT),
                    Value::Null,
                    json!(heading),
                    json!(TARGET_RADIUS),
                    json!(0),
                ],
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
            plan([0.0; 3], &target, None),
            Move::Walk {
                to: [2.0, 0.0, 0.0],
                speed: 2.0,
                heading: 90.0
            }
        );
        // A task is not given again sooner than every TASK_EVERY.
        assert_eq!(
            plan([0.0; 3], &target, Some(Duration::from_millis(100))),
            Move::Hold
        );
        // Far away: put there, whatever the last task.
        assert_eq!(
            plan([10.0, 0.0, 0.0], &target, Some(Duration::ZERO)),
            Move::Snap {
                at: [1.0, 0.0, 0.0],
                heading: 90.0
            }
        );
        // Standing on the spot: only turned.
        assert_eq!(
            plan([1.1, 0.0, 0.0], &at(1.0, Gait::Still, 0), None),
            Move::Face { heading: 90.0 }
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
            plan([0.0; 3], &pose, None),
            Move::Walk {
                to: [1.25, 0.0, 0.0],
                speed: 1.0,
                heading: 90.0
            }
        );
        // Far from it, it is put there.
        assert!(matches!(
            plan([20.0, 0.0, 0.0], &pose, None),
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
            plan([0.0; 3], &target, None),
            Move::Aim {
                to: [2.0, 0.0, 0.0],
                at: [5.0, 5.0, 0.0]
            }
        );
    }
}
