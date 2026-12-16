// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A simulated copy's task: started with the game's own tasks, and seen ended.

use std::time::{Duration, Instant};

use romevi_game::spawn::{AnimFlags, ScriptedAnim};
use romevi_session::PlayerId;
use romevi_session::entity::{EntityId, Task};
use serde_json::{Value, json};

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
                "CLEAR_PED_TASKS",
                &[ped.clone(), json!(false), json!(false)],
            );
            game.run("TASK_STAND_STILL", &[ped, json!(-1)])
        }
        Task::Wander => game.run("TASK_WANDER_STANDARD", &[ped, json!(10.0), json!(10)]),
        Task::GoTo { to, speed } => game.run(
            "TASK_GO_TO_COORD_ANY_MEANS",
            &[
                ped,
                motion::vector(to.map(f32::from_bits)),
                json!(f32::from(*speed) / 100.0),
                Value::Null,
                json!(false),
                json!(0),
                json!(-1.0),
            ],
        ),
        Task::Follow {
            target: id,
            offset,
            speed,
        } => {
            let Some(other) = target(game, me, *id) else {
                return false;
            };
            game.run(
                "TASK_FOLLOW_TO_OFFSET_OF_ENTITY",
                &[
                    ped,
                    other,
                    motion::vector(offset.map(|o| f32::from(o) / 100.0)),
                    json!(f32::from(*speed) / 100.0),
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
        Task::EnterVehicle { vehicle, seat } => {
            let Some(car) = registry::vehicle(*vehicle) else {
                return false;
            };
            game.run(
                "TASK_ENTER_VEHICLE",
                &[
                    ped,
                    handle(car),
                    json!(20_000),
                    json!(seat),
                    json!(1.0),
                    json!(1),
                ],
            )
        }
        Task::LeaveVehicle { vehicle } => {
            let Some(car) = registry::vehicle(*vehicle) else {
                return false;
            };
            game.run(
                "TASK_LEAVE_VEHICLE",
                &[ped, handle(car), json!(0), json!(0), json!(0), json!(0)],
            )
        }
        Task::Animation {
            dictionary,
            name,
            flags,
            ai_flags,
            ..
        } => animate(game, guid, dictionary, name, *flags, *ai_flags),
        Task::Combat { target: id } => {
            let Some(other) = target(game, me, *id) else {
                return false;
            };
            game.run(
                "TASK_COMBAT_PED",
                &[ped, other, json!(0), json!(16), json!(0), json!(0)],
            )
        }
    }
}

/// The block an animation of `dictionary` and `name` is played with. `flags` are the game's own
/// animation flags (`eAnimFlags`, `romevi_game::spawn::anim_flags`) and `ai_flags` its animation
/// task's (`eTaskAnimationAiFlags`, `romevi_game::spawn::ai_flags`), as the resource gave them:
/// nothing translates another game's.
pub(super) fn animation(dictionary: &str, name: &str, flags: i32, ai_flags: i32) -> ScriptedAnim {
    ScriptedAnim::new(
        romevi_session::natives::joaat(dictionary),
        romevi_session::natives::joaat(name),
        AnimFlags::anim_ai(u64::from(flags as u32), u64::from(ai_flags as u32)),
    )
}

/// Play an animation on `ped` (this build has no `TASK_PLAY_ANIM`: its one animation native is
/// `PLAY_ENTITY_SCRIPTED_ANIM`, which takes a block, docs/design/NATIVES-TRACED.md). Whether it
/// could start now: false while the dictionary loads. A dictionary the game does not have is
/// not waited for; the task then ends as one the ped does not run.
pub(super) fn animate(
    game: &Game,
    guid: u128,
    dictionary: &str,
    name: &str,
    flags: i32,
    ai_flags: i32,
) -> bool {
    let block = animation(dictionary, name, flags, ai_flags);
    let hash = json!(romevi_session::natives::joaat(dictionary));
    if !game.bool("DOES_ANIM_DICT_EXIST", std::slice::from_ref(&hash)) {
        tracing::debug!("no animation dictionary {dictionary}");
        return true;
    }
    game.run("REQUEST_ANIM_DICT", std::slice::from_ref(&hash));
    if !game.bool("HAS_ANIM_DICT_LOADED", &[hash]) {
        return false;
    }
    // SAFETY: the entity's two cells, then the address of the framework's own block, which
    // lives on this frame through the call and is as large as the native reads (the task copies
    // what it keeps).
    unsafe {
        game.raw(
            "PLAY_ENTITY_SCRIPTED_ANIM",
            &[guid as u64, (guid >> 64) as u64, (&raw const block) as u64],
        )
    };
    true
}

/// Whether `task`, started `since`, has ended on `ped`. Standing, wandering, following and
/// fighting go on until another task.
pub(super) fn ended(game: &Game, ped: &Value, task: &Task, since: Instant, at: [f32; 3]) -> bool {
    match task {
        Task::Animation {
            dictionary,
            name,
            flags,
            duration,
            ai_flags,
        } => {
            let block = animation(dictionary, name, *flags, *ai_flags);
            // A duration ends it here (the game plays the clip's own length).
            if *duration > 0 && since.elapsed().as_millis() >= u128::from(duration.unsigned_abs()) {
                if block.secondary() {
                    game.run("CLEAR_PED_SECONDARY_TASK", std::slice::from_ref(ped));
                } else {
                    game.run(
                        "CLEAR_PED_TASKS",
                        &[ped.clone(), json!(false), json!(false)],
                    );
                }
                return true;
            }
            // Or the game no longer runs it: played out, interrupted, or never started.
            since.elapsed() >= SETTLE
                && game.int(
                    "GET_SCRIPT_TASK_STATUS",
                    &[ped.clone(), json!(block.task_id())],
                ) == Some(NO_TASK)
        }
        _ if since.elapsed() < SETTLE => false,
        Task::GoTo { to, .. } => {
            let to = to.map(f32::from_bits);
            let d: f32 = (0..3).map(|i| (to[i] - at[i]).powi(2)).sum::<f32>().sqrt();
            // Or the game no longer runs it (given up, or taken over).
            d <= ARRIVED
                || game.int("GET_SCRIPT_TASK_STATUS", &[ped.clone(), json!(GO_TO_TASK)])
                    == Some(NO_TASK)
        }
        Task::EnterVehicle { vehicle, .. } => registry::vehicle(*vehicle).is_some_and(|car| {
            game.bool(
                "IS_PED_IN_VEHICLE",
                &[
                    ped.clone(),
                    handle(car),
                    json!(false),
                    json!(false),
                    json!(false),
                ],
            )
        }),
        Task::LeaveVehicle { .. } => !game.bool(
            "IS_PED_IN_ANY_VEHICLE",
            &[ped.clone(), json!(false), json!(false), json!(false)],
        ),
        Task::Stand | Task::Wander | Task::Follow { .. } | Task::Combat { .. } => false,
    }
}
