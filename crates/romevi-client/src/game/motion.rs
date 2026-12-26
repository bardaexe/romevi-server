// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Moving an entity in this game: put somewhere, or a ped held to a pose with its legs walking
//! (running, sprinting), the way the stand-ins and the copies of shared peds another game
//! simulates are moved ([`steer`]).
//!
//! **Headings are radians here** (see [`super::angles`]). `GET_ENTITY_HEADING` gives 0 to 2 pi and
//! `SET_ENTITY_HEADING` wraps what it takes by 2 pi (both read in the game's code, and seen in
//! play on 25 December 2026: the headings a game reported were the way its player ran, in
//! radians).

use std::f32::consts::TAU;
use std::time::Instant;

use romevi_session::{Action, Gait, Transform};
use serde_json::{Value, json};

use crate::game::{Game, native};

pub(crate) mod steer;
pub(crate) use steer::{Kept, Step, Task};

/// The walking tasks' `targetRadius`, in metres.
const TARGET_RADIUS: f32 = 0.25;
/// `TASK_GO_STRAIGHT_TO_COORD`'s time in ms: none.
const NO_TIME_LIMIT: i32 = -1;
/// `TASK_STAND_STILL`'s time in ms: until it is given another task.
const UNTIL_TOLD: i32 = -1;

pub(crate) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

pub(crate) fn vector(v: [f32; 3]) -> Value {
    json!({"x": v[0], "y": v[1], "z": v[2]})
}

/// Put `entity` at `at`, turned `heading` (radians), standing.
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

/// Bring `ped` to `at` as it is: it keeps its task and its stride. The flag is the one the combat
/// roll glides the player's own body with.
fn bring(game: &Game, ped: &Value, at: [f32; 3]) {
    game.run(
        native!("SET_ENTITY_COORDS_NO_OFFSET"),
        &[
            ped.clone(),
            vector(at),
            json!(true),
            json!(false),
            json!(false),
            json!(0.0),
        ],
    );
}

/// Whether the game has `ped` limp (ragdolling): such a ped is never moved, seated, put or has
/// its ragdoll switched off, because the game crashes when a limp ped's ragdoll is ended from
/// a script while the game's own workers still use it; it gets up by itself.
pub(crate) fn limp(game: &Game, ped: &Value) -> bool {
    game.bool(native!("IS_PED_RAGDOLL"), std::slice::from_ref(ped))
}

/// Hold a ped this game does not simulate to `pose` for this frame ([`steer::follow`]), with what
/// is `kept` of it between frames (none: something else had it). With `acting` an act of its
/// player's moves its body, and it is only brought along. Player stand-ins and copies of shared
/// peds another game simulates both move this way. Where the game had it and what it was told,
/// for the log and the flight recorder.
pub(crate) fn walk(
    game: &Game,
    ped: &Value,
    kept: &mut Option<Kept>,
    pose: &Transform,
    acting: bool,
) -> Walked {
    let at = game.vector(native!("GET_ENTITY_COORDS"), &[ped.clone(), json!(true)]);
    let facing = game.float(native!("GET_ENTITY_HEADING"), std::slice::from_ref(ped));
    let seen = (at.unwrap_or([f32::MAX; 3]), facing);
    let step = steer::follow(seen, pose, kept, acting, Instant::now());
    carry_out(game, ped, &step);
    Walked {
        at,
        facing,
        told: step.word(),
        snapped: step.put,
    }
}

/// The natives of `step`.
fn carry_out(game: &Game, ped: &Value, step: &Step) {
    match (step.place, step.heading) {
        (Some(at), Some(heading)) if step.put => return put(game, ped, at, heading),
        (place, heading) => {
            if let Some(at) = place {
                bring(game, ped, at);
            }
            if let Some(heading) = heading {
                game.run(
                    native!("SET_ENTITY_HEADING"),
                    &[ped.clone(), json!(heading)],
                );
            }
        }
    }
    match step.task {
        None => {}
        Some(Task::Halt) => {
            game.run(
                native!("CLEAR_PED_TASKS_IMMEDIATELY"),
                &[ped.clone(), json!(false), json!(false)],
            );
            game.run(
                native!("TASK_STAND_STILL"),
                &[ped.clone(), json!(UNTIL_TOLD)],
            );
        }
        Some(Task::Stand) => {
            game.run(
                native!("TASK_STAND_STILL"),
                &[ped.clone(), json!(UNTIL_TOLD)],
            );
        }
        Some(Task::Walk { to, speed, heading }) => {
            game.run(
                native!("TASK_GO_STRAIGHT_TO_COORD"),
                &go_straight(ped, to, speed, heading),
            );
        }
        Some(Task::Aim { to, at }) => {
            game.run(
                native!("TASK_GO_TO_COORD_WHILE_AIMING_AT_COORD"),
                &[
                    ped.clone(),
                    vector(to),
                    vector(at),
                    json!(TARGET_RADIUS),
                    json!(0.0),
                    json!(0),
                    json!(1),
                    json!(0),
                    Value::Null,
                ],
            );
        }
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
        cell(heading.to_bits(), 0),
        cell(0, 0),
        cell(0, 0),
        cell(0, 0),
        vector([0.0; 3]),
    ]
}

/// What [`walk`] did: where the game had the ped before and which way it faced (radians), what it
/// was told (none when nothing was asked of it), and whether it was put there because it was
/// too far.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Walked {
    pub at: Option<[f32; 3]>,
    pub facing: Option<f32>,
    pub told: Option<&'static str>,
    pub snapped: bool,
}

impl Step {
    /// What a ped was told, in a word for the log (none: it keeps its task).
    fn word(&self) -> Option<&'static str> {
        match self.task {
            _ if self.put => Some("put"),
            Some(Task::Walk { .. }) => Some("walk"),
            Some(Task::Aim { .. }) => Some("aim"),
            Some(Task::Stand) => Some("stand"),
            Some(Task::Halt) => Some("halt"),
            None => None,
        }
    }
}

/// The gait a ped moving at `velocity` (metres a second) has, by its speed over the ground.
pub(crate) fn gait_of(velocity: [f32; 3]) -> Gait {
    Gait::of_velocity(velocity)
}

/// A shared ped's interpolated place, heading (radians, as the game gave it) and velocity as the pose [`walk`]
/// follows; none for a place the motion format refuses.
pub(crate) fn pose_of(at: [f32; 3], heading: f32, velocity: [f32; 3]) -> Option<Transform> {
    Transform::new(at, heading.rem_euclid(TAU))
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

    #[test]
    fn a_walk_is_laid_out_as_the_native_reads_it() {
        use std::f32::consts::PI;
        const TARGET: [f32; 3] = [1.0, 2.0, 3.0];
        const RUN_SPEED: f32 = 2.0;
        let native = romevi_natives::table()
            .find("TASK_GO_STRAIGHT_TO_COORD")
            .unwrap();
        let ped = json!("000000000000000A000000000000000B");
        let mut scratch = romevi_natives::Scratch::heap(romevi_natives::SCRATCH_BYTES);
        let args = go_straight(&ped, TARGET, RUN_SPEED, PI);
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
        assert_eq!(floats[8], PI);
        // No entity and no place to face: the heading counts.
        assert!(fields[9..].iter().all(|&field| field == 0));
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
        let pose = pose_of([1.0, 0.0, 0.0], -1.0, [1.0, 0.0, 0.0]).unwrap();
        assert_eq!(pose.action().gait, Gait::Walk);
        assert!((pose.heading() - (TAU - 1.0)).abs() < 1e-6);
        assert!(pose_of([f32::NAN, 0.0, 0.0], 0.0, [0.0; 3]).is_none());
    }
}
