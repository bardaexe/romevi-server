// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A simulated copy's task: started with the game's own tasks, and seen ended.

use std::time::{Duration, Instant};

use romevi_game::spawn::{AnimFlags, ScriptedAnim};
use romevi_session::PlayerId;
use romevi_session::clip::blend_seconds;
use romevi_session::entity::{EntityId, Task};
use serde_json::{Value, json};

use crate::game::driving::{drive_about, drive_to};
use crate::game::native;
use crate::game::{Game, entity as handle, motion};
use crate::world::registry;

/// A go-to task has ended within this of its point.
pub(super) const ARRIVED: f32 = 1.5;

/// A task is not checked for its end before it has run this long.
pub(super) const SETTLE: Duration = Duration::from_millis(500);

/// `TASK_GO_TO_COORD_ANY_MEANS`'s script task, as `GET_SCRIPT_TASK_STATUS` names it.
pub(super) const GO_TO_TASK: i32 = 0x51;

/// `GET_SCRIPT_TASK_STATUS`: the ped is not running that script task.
pub(super) const NO_TASK: i64 = 7;

/// `TASK_WANDER_STANDARD`'s `heading` and `flags`.
const WANDER_HEADING: f32 = 10.0;
const WANDER_FLAGS: i32 = 10;
/// A task's speeds and offsets come in hundredths (of m/s, of metres).
const HUNDREDTHS: f32 = 100.0;
/// `TASK_ENTER_VEHICLE`'s `timeout`, in milliseconds.
const ENTER_TIMEOUT_MS: i32 = 20_000;
/// The same, as a time.
pub(super) const ENTER_TIMEOUT: Duration = Duration::from_millis(ENTER_TIMEOUT_MS as u64);
/// `TASK_COMBAT_PED`'s `threatResponseFlags`; its `combatFlags`, the cell before it, stay 0.
const THREAT_RESPONSE_FLAGS: i32 = 16;
/// `TASK_ACHIEVE_HEADING`'s `timeout`, in milliseconds: a turn is given up after it.
const TURN_TIMEOUT_MS: i32 = 5_000;
/// How long a turn runs before it counts as ended, whatever its heading.
const TURN_TIMEOUT: Duration = Duration::from_millis(TURN_TIMEOUT_MS as u64);
/// A turn has ended within this many degrees of its heading.
const TURN_DONE: f32 = 5.0;
/// A whole turn, in degrees.
const FULL_TURN: f32 = 360.0;
/// A ped riding with a player follows them this far behind, in centimetres, on foot.
const RIDE_OFFSET: [i16; 3] = [0, -100, 0];
/// And at this speed, in centimetres a second: it runs to keep up.
const RIDE_SPEED: u16 = 200;
/// A ped's guid in the two 64-bit cells natives take: the high half after this shift.
const HIGH_HALF: u32 = 64;
/// `TASK_FLEE_PED`'s `fleeType` and `fleeFlags` (the 64-bit cell): the game's plain flight.
const FLEE_TYPE: i32 = 0;
const FLEE_FLAGS: i64 = 0;
/// `TASK_COWER`'s `duration`: until another task.
const COWER_UNTIL_ANOTHER: i32 = -1;
/// `TASK_COWER`'s `emotionalPreset`: none.
const COWER_PRESET: u32 = 0;

/// A drive to a place has ended within this many metres more than its stop range: the driver
/// sits off the car's middle, and the car brakes to a stop about the range away (needs checking
/// in the game).
pub(super) const DRIVE_ARRIVAL_SLACK: f32 = 2.5;

/// The game's entity for a task's target: a player (the local one or a stand-in), a shared ped
/// or a shared vehicle.
pub(super) fn target(game: &Game, me: Option<PlayerId>, id: u64) -> Option<Value> {
    match EntityId::new(id) {
        Some(entity) => registry::ped(entity)
            .or_else(|| registry::vehicle(entity))
            .map(handle),
        None if Some(PlayerId::new(id)) == me => game.ped(),
        None => registry::stand_in(PlayerId::new(id)).map(handle),
    }
}

/// Start `task` on `ped` (this game's `guid`); whether it could start now (a target out of
/// reach, or an animation's dictionary, waits).
pub(super) fn start(game: &Game, me: Option<PlayerId>, guid: u128, task: &Task) -> bool {
    let ped = handle(guid);
    match task {
        Task::Stand => {
            game.run(
                native!("CLEAR_PED_TASKS"),
                &[ped.clone(), json!(false), json!(false)],
            );
            game.run(native!("TASK_STAND_STILL"), &[ped, json!(-1)])
        }
        Task::Wander => game.run(
            native!("TASK_WANDER_STANDARD"),
            &[ped, json!(WANDER_HEADING), json!(WANDER_FLAGS)],
        ),
        Task::GoTo { to, speed } => go_to(game, ped, *to, *speed),
        Task::Follow {
            target: id,
            offset,
            speed,
        } => {
            let Some(other) = target(game, me, *id) else {
                return false;
            };
            follow(game, ped, other, *offset, *speed)
        }
        Task::EnterVehicle { vehicle, seat } => {
            let Some(car) = registry::vehicle(*vehicle) else {
                return false;
            };
            enter(game, ped, car, *seat)
        }
        Task::LeaveVehicle { vehicle } => {
            let Some(car) = registry::vehicle(*vehicle) else {
                return false;
            };
            game.run(
                native!("TASK_LEAVE_VEHICLE"),
                &[ped, handle(car), json!(0), json!(0), json!(0), json!(0)],
            )
        }
        Task::Animation { dictionary, .. } => match animation(task) {
            Some(block) => animate(game, guid, dictionary, &block),
            None => false,
        },
        Task::Turn { heading } => turn(game, ped, f32::from_bits(*heading)),
        // On foot it follows its player; `riding` seats it in their vehicle.
        Task::Ride { player } => {
            let Some(other) = target(game, me, *player) else {
                return false;
            };
            follow(game, ped, other, RIDE_OFFSET, RIDE_SPEED)
        }
        Task::Combat { target: id } => {
            let Some(other) = target(game, me, *id) else {
                return false;
            };
            let flags = json!(THREAT_RESPONSE_FLAGS);
            game.run(
                native!("TASK_COMBAT_PED"),
                &[ped, other, json!(0), flags, json!(0), json!(0)],
            )
        }
        Task::Flee { .. } | Task::Cower => afraid(game, me, ped, task),
        Task::Drive { .. } | Task::DriveTo { .. } => drive(game, guid, task),
    }
}

/// Start a drive, about or to a place: only once the ped sits in its car (until then it waits,
/// tried again).
fn drive(game: &Game, guid: u128, task: &Task) -> bool {
    let (Task::Drive { vehicle, .. } | Task::DriveTo { vehicle, .. }) = task else {
        return false;
    };
    let Some(car) = registry::vehicle(*vehicle) else {
        return false;
    };
    if !in_car(game, &handle(guid), car) {
        return false;
    }
    match task {
        Task::Drive { speed, .. } => drive_about(game, guid, car, f32::from(*speed) / HUNDREDTHS),
        Task::DriveTo {
            to, speed, stop, ..
        } => drive_to(
            game,
            car,
            to.map(f32::from_bits),
            f32::from(*speed) / HUNDREDTHS,
            f32::from(*stop) / HUNDREDTHS,
        ),
        _ => false,
    }
}

/// Whether `ped` sits in `car` (`IS_PED_IN_VEHICLE`, not counting getting in).
fn in_car(game: &Game, ped: &Value, car: u128) -> bool {
    game.bool(
        native!("IS_PED_IN_VEHICLE"),
        &[
            ped.clone(),
            handle(car),
            json!(false),
            json!(false),
            json!(false),
        ],
    )
}

/// Start fleeing from someone (false while they are not in this game: tried again) or cowering.
fn afraid(game: &Game, me: Option<PlayerId>, ped: Value, task: &Task) -> bool {
    match task {
        Task::Flee { target: id } => match target(game, me, *id) {
            Some(other) => game.run(native!("TASK_FLEE_PED"), &flee_arguments(ped, other)),
            None => false,
        },
        _ => cower(game, ped),
    }
}

/// `ped` cowers where it stands until another task.
fn cower(game: &Game, ped: Value) -> bool {
    game.run(native!("TASK_COWER"), &cower_arguments(ped))
}

/// `TASK_FLEE_PED`'s arguments: `ped` runs from `other` the game's plain way.
pub(super) fn flee_arguments(ped: Value, other: Value) -> [Value; 4] {
    [ped, other, json!(FLEE_TYPE), json!(FLEE_FLAGS)]
}

/// `TASK_COWER`'s arguments: `ped` cowers until another task, from nobody in particular (a null
/// ped: its two cells 0), with no emotional preset.
pub(super) fn cower_arguments(ped: Value) -> [Value; 4] {
    [
        ped,
        json!(COWER_UNTIL_ANOTHER),
        Value::Null,
        json!(COWER_PRESET),
    ]
}

/// `TASK_GO_TO_COORD_ANY_MEANS`: `ped` goes to `to` (f32 bits) at `speed` (cm/s).
fn go_to(game: &Game, ped: Value, to: [u32; 3], speed: u16) -> bool {
    game.run(
        native!("TASK_GO_TO_COORD_ANY_MEANS"),
        &[
            ped,
            motion::vector(to.map(f32::from_bits)),
            json!(f32::from(speed) / HUNDREDTHS),
            Value::Null,
            json!(false),
            json!(0),
            json!(-1.0),
        ],
    )
}

/// `TASK_FOLLOW_TO_OFFSET_OF_ENTITY`: `ped` follows `other` at `offset` (cm) and `speed` (cm/s).
fn follow(game: &Game, ped: Value, other: Value, offset: [i16; 3], speed: u16) -> bool {
    game.run(
        native!("TASK_FOLLOW_TO_OFFSET_OF_ENTITY"),
        &[
            ped,
            other,
            motion::vector(offset.map(|o| f32::from(o) / HUNDREDTHS)),
            json!(f32::from(speed) / HUNDREDTHS),
            json!(-1),
            json!(1.0),
            json!(true),
            json!(false),
            json!(false),
            json!(false),
            json!(false),
        ],
    )
}

/// `TASK_ENTER_VEHICLE`: `ped` gets into `seat` of `car`.
pub(super) fn enter(game: &Game, ped: Value, car: u128, seat: i8) -> bool {
    game.run(
        native!("TASK_ENTER_VEHICLE"),
        &[
            ped,
            handle(car),
            json!(ENTER_TIMEOUT_MS),
            json!(seat),
            json!(1.0),
            json!(1),
        ],
    )
}

/// The block an animation task is played with (none for another task): its clip, the game's
/// own animation flags (`eAnimFlags`, `romevi_game::spawn::anim_flags`), its animation task's
/// (`eTaskAnimationAiFlags`, `romevi_game::spawn::ai_flags`) and IK flags (`eIkControlFlags`,
/// `romevi_game::spawn::ik_flags`), as the resource gave them (nothing translates another
/// game's), and its blends.
pub(super) fn animation(task: &Task) -> Option<ScriptedAnim> {
    let Task::Animation {
        dictionary,
        name,
        flags,
        ai_flags,
        ik_flags,
        blend_in_ms,
        blend_out_ms,
        ..
    } = task
    else {
        return None;
    };
    let flags = AnimFlags::scripted(
        u64::from(*flags as u32),
        u64::from(*ai_flags as u32),
        u64::from(*ik_flags as u32),
    );
    Some(
        ScriptedAnim::new(
            romevi_natives::joaat(dictionary),
            romevi_natives::joaat(name),
            flags,
        )
        .blending(blend_seconds(*blend_in_ms), blend_seconds(*blend_out_ms)),
    )
}

/// Whether the animations of `dictionary` are still loading (asked for here). One the game does not
/// have is not waited for.
pub(super) fn dictionary_loads(game: &Game, dictionary: &str) -> bool {
    let hash = json!(romevi_natives::joaat(dictionary));
    if !game.bool(native!("DOES_ANIM_DICT_EXIST"), std::slice::from_ref(&hash)) {
        tracing::debug!("no animation dictionary {dictionary}");
        return false;
    }
    game.run(native!("REQUEST_ANIM_DICT"), std::slice::from_ref(&hash));
    !game.bool(native!("HAS_ANIM_DICT_LOADED"), &[hash])
}

/// Play `block`, an animation of `dictionary`, on `ped` (this build has no `TASK_PLAY_ANIM`: its
/// one animation native is `PLAY_ENTITY_SCRIPTED_ANIM`, which takes a block,
/// docs/design/NATIVES-TRACED.md). Whether it could start now: false while the dictionary
/// loads. A dictionary the game does not have is not waited for; the task then ends as one the
/// ped does not run.
pub(super) fn animate(game: &Game, guid: u128, dictionary: &str, block: &ScriptedAnim) -> bool {
    if dictionary_loads(game, dictionary) {
        return false;
    }
    // SAFETY: the entity's two cells, then the address of the framework's own block, which
    // the caller holds through the call and is as large as the native reads (the task copies
    // what it keeps).
    unsafe {
        game.raw(
            native!("PLAY_ENTITY_SCRIPTED_ANIM"),
            &[
                guid as u64,
                (guid >> HIGH_HALF) as u64,
                std::ptr::from_ref(block) as u64,
            ],
        )
    };
    true
}

/// Whether `task`, started `since`, has ended on `ped`. Standing, wandering, following,
/// fighting, fleeing, cowering and driving about go on until another task (the server ends a
/// drive when the ped leaves the driver's seat, dies or the car is wrecked).
pub(super) fn ended(game: &Game, ped: &Value, task: &Task, since: Instant, at: [f32; 3]) -> bool {
    match task {
        Task::Animation { duration, .. } => {
            let Some(block) = animation(task) else {
                return true;
            };
            // A duration ends it here (the game plays the clip's own length).
            if *duration > 0 && since.elapsed().as_millis() >= u128::from(duration.unsigned_abs()) {
                if block.secondary() {
                    game.run(
                        native!("CLEAR_PED_SECONDARY_TASK"),
                        std::slice::from_ref(ped),
                    );
                } else {
                    game.run(
                        native!("CLEAR_PED_TASKS"),
                        &[ped.clone(), json!(false), json!(false)],
                    );
                }
                return true;
            }
            // Or the game no longer runs it: played out, interrupted, or never started.
            since.elapsed() >= SETTLE
                && game.int(
                    native!("GET_SCRIPT_TASK_STATUS"),
                    &[ped.clone(), json!(block.task_id())],
                ) == Some(NO_TASK)
        }
        _ if since.elapsed() < SETTLE => false,
        Task::GoTo { to, .. } => {
            // Or the game no longer runs it (given up, or taken over).
            within(*to, at, ARRIVED)
                || game.int(
                    native!("GET_SCRIPT_TASK_STATUS"),
                    &[ped.clone(), json!(GO_TO_TASK)],
                ) == Some(NO_TASK)
        }
        Task::EnterVehicle { vehicle, .. } => {
            registry::vehicle(*vehicle).is_some_and(|car| in_car(game, ped, car))
        }
        // There within its range, or out of its car.
        Task::DriveTo {
            vehicle, to, stop, ..
        } => {
            let reach = f32::from(*stop) / HUNDREDTHS + DRIVE_ARRIVAL_SLACK;
            within(*to, at, reach)
                || !registry::vehicle(*vehicle).is_some_and(|car| in_car(game, ped, car))
        }
        Task::LeaveVehicle { .. } => !game.bool(
            native!("IS_PED_IN_ANY_VEHICLE"),
            &[ped.clone(), json!(false), json!(false), json!(false)],
        ),
        Task::Turn { heading } => {
            since.elapsed() >= TURN_TIMEOUT
                || game
                    .float(native!("GET_ENTITY_HEADING"), std::slice::from_ref(ped))
                    .is_some_and(|now| turned(now.to_degrees(), f32::from_bits(*heading)))
        }
        Task::Stand
        | Task::Wander
        | Task::Follow { .. }
        | Task::Combat { .. }
        | Task::Ride { .. }
        | Task::Flee { .. }
        | Task::Cower
        | Task::Drive { .. } => false,
    }
}

/// Whether `at` is within `reach` metres of `to` (f32 bits).
fn within(to: [u32; 3], at: [f32; 3], reach: f32) -> bool {
    let to = to.map(f32::from_bits);
    let distance: f32 = (0..3).map(|i| (to[i] - at[i]).powi(2)).sum::<f32>().sqrt();
    distance <= reach
}

/// The arguments of `TASK_ACHIEVE_HEADING` that turn `ped` to `heading` (degrees).
pub(super) fn turning(ped: Value, heading: f32) -> [Value; 3] {
    [ped, json!(heading.to_radians()), json!(TURN_TIMEOUT_MS)]
}

/// Turn `ped` to `heading` (degrees, as the order counts; the game counts radians).
fn turn(game: &Game, ped: Value, heading: f32) -> bool {
    game.run(native!("TASK_ACHIEVE_HEADING"), &turning(ped, heading))
}

/// Whether a ped heading `now` faces `heading` (both degrees) within [`TURN_DONE`].
fn turned(now: f32, heading: f32) -> bool {
    let apart = (now - heading).rem_euclid(FULL_TURN);
    apart.min(FULL_TURN - apart) <= TURN_DONE
}
