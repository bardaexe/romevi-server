// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit dc54648c:
// `mods/sixm/src/world.rs` (`clear_between`, `first_hit`, `SOLID`, `PASSES`), `mods/sixm/src/race.rs`
// (`ground_under`, `ground_fits`) and `mods/sixm/src/roll.rs` (`block`, `jump_pressed`,
// `aiming`). Changed by the ROME VI contributors, 2026: through the framework's `Game` with its
// typed out-arguments; the actions are their names' hashes; named constants.

//! What the roll asks the game and tells it: the Jump press, the actions kept from the game,
//! walls on a line, the ground under a place, and the body moved and turned.

use romevi_session::action;
use serde_json::{Value, json};

use crate::game::{Game, native};

/// The control group the player's own actions are read in.
const PLAYER_CONTROLS: u32 = 0;
/// The game's actions, each the joaat hash of its name. `INPUT_JUMP`: jump (Space, the pad's A).
pub(super) const JUMP: u32 = 0xD9D0_E1C0;
/// `INPUT_ATTACK`: fire.
pub(super) const ATTACK: u32 = 0x07CE_1E61;
/// `INPUT_AIM`: aim.
pub(super) const AIM: u32 = 0xF84F_A74F;
/// `INPUT_SPRINT`: sprint.
pub(super) const SPRINT: u32 = 0x8FFC_75D6;
/// `INPUT_DUCK`: crouch.
pub(super) const DUCK: u32 = 0xDB09_6B85;
/// The head's bone tag in this game.
const HEAD_TAG: i64 = 21030;
/// What a line stops at: the map, vehicles, people, objects and glass (not plants).
const SOLID: i64 = 1 | 2 | 4 | 8 | 16 | 64;
/// What it passes: things without collision.
const PASSES: i64 = 4;
/// What a finished line test says.
const TEST_DONE: i64 = 2;
/// How many things the body carries a line may pass through before it gives up.
const MOST_CARRIED: usize = 3;
/// A line that met something the body carries goes on this far past it (metres)...
const PAST_CARRIED: f32 = 0.03;
/// ...unless it is this near its end.
const NEAR_END: f32 = 0.05;
/// The ground is looked for from this high over a place (metres)...
const GROUND_ABOVE: f32 = 1.0;
/// ...and believed this far under it.
const GROUND_BELOW: f32 = 5.0;

fn place(at: [f32; 3]) -> Value {
    json!({"x": at[0], "y": at[1], "z": at[2]})
}

/// Whether the local player free-aims now.
pub(super) fn aiming(game: &Game) -> bool {
    let player = game.int(native!("PLAYER_ID"), &[]).unwrap_or(0);
    game.bool(native!("IS_PLAYER_FREE_AIMING"), &[json!(player)])
}

/// Whether Jump was pressed this frame.
pub(super) fn jump_pressed(game: &Game) -> bool {
    game.bool(
        native!("IS_CONTROL_JUST_PRESSED"),
        &[json!(PLAYER_CONTROLS), json!(JUMP)],
    )
}

/// Keep these actions from the game this frame.
pub(super) fn block(game: &Game, actions: &[u32]) {
    for action in actions {
        game.run(
            native!("DISABLE_CONTROL_ACTION"),
            &[json!(PLAYER_CONTROLS), json!(action), json!(true)],
        );
    }
}

/// Whether the body is vaulting, or held by something (attached).
pub(super) fn busy(game: &Game, ped: &Value) -> bool {
    let one = std::slice::from_ref(ped);
    game.bool(native!("IS_PED_VAULTING"), one) || game.bool(native!("IS_ENTITY_ATTACHED"), one)
}

/// Whether the reading's flags end a roll at once: dead, in a seat or falling over.
pub(super) fn flags_cut_short(flags: u16) -> bool {
    flags & (action::DEAD | action::IN_VEHICLE | action::RAGDOLL) != 0
}

/// Whether they let a roll go on: also not swimming or climbing.
pub(super) fn flags_go_on(flags: u16) -> bool {
    !flags_cut_short(flags) && flags & (action::SWIMMING | action::CLIMBING) == 0
}

/// Whether they let one start: also not jumping or in the air.
pub(super) fn flags_start(flags: u16) -> bool {
    flags_go_on(flags) && flags & (action::JUMPING | action::IN_AIR) == 0
}

/// The first solid thing on the line from `from` to `to` and where it is; none when the line is
/// clear; an error when the game gave no answer.
fn first_hit(
    game: &Game,
    from: [f32; 3],
    to: [f32; 3],
    ignore: &Value,
) -> Result<Option<([f32; 3], Value)>, ()> {
    let args = [
        place(from),
        place(to),
        json!(SOLID),
        ignore.clone(),
        json!(PASSES),
    ];
    let probe = game
        .int(
            native!("START_EXPENSIVE_SYNCHRONOUS_SHAPE_TEST_LOS_PROBE"),
            &args,
        )
        .ok_or(())?;
    if probe <= 0 {
        return Err(());
    }
    let outs = [
        json!(probe),
        json!({"out": "bool"}),
        json!({"out": "vector3"}),
        json!({"out": "vector3"}),
        json!({"out": "entity"}),
        json!(false),
    ];
    let results = game
        .call(native!("GET_SHAPE_TEST_RESULT"), &outs)
        .ok_or(())?;
    if results.first().and_then(Value::as_i64) != Some(TEST_DONE) {
        return Err(());
    }
    if results.get(1).and_then(Value::as_bool) != Some(true) {
        return Ok(None);
    }
    let at = results
        .get(2)
        .and_then(crate::game::calls::vector)
        .ok_or(())?;
    Ok(Some((at, results.get(4).cloned().unwrap_or(Value::Null))))
}

/// Whether nothing solid stands on the line from `from` to `to` but the body `ped` and what it
/// carries; none when the game gives no answer.
pub(super) fn clear_between(
    game: &Game,
    from: [f32; 3],
    to: [f32; 3],
    ped: &Value,
) -> Option<bool> {
    let mut from = from;
    for _ in 0..MOST_CARRIED {
        let Some((at, thing)) = first_hit(game, from, to, ped).ok()? else {
            return Some(true);
        };
        let holder = || {
            game.entity(
                native!("GET_ENTITY_ATTACHED_TO"),
                std::slice::from_ref(&thing),
            )
        };
        if !thing.is_string() || holder().as_ref() != Some(ped) {
            return Some(false);
        }
        let left = (0..3).map(|k| (to[k] - at[k]).powi(2)).sum::<f32>().sqrt();
        if left < NEAR_END {
            return Some(true);
        }
        let past = PAST_CARRIED / left;
        from = std::array::from_fn(|k| at[k] + (to[k] - at[k]) * past);
    }
    None
}

/// The ground under `at`: what the game finds from a little above it to a few metres below.
pub(super) fn ground_under(game: &Game, at: [f32; 3]) -> Option<f32> {
    let from = [at[0], at[1], at[2] + GROUND_ABOVE];
    let results = game.call(
        native!("GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD"),
        &[
            place(from),
            json!({"out": "float"}),
            json!({"out": "vector3"}),
        ],
    )?;
    let found = results.first().and_then(Value::as_bool) == Some(true);
    let ground = results.get(1).and_then(Value::as_f64)? as f32;
    let fits =
        ground.is_finite() && ground <= at[2] + GROUND_ABOVE && ground >= at[2] - GROUND_BELOW;
    (found && fits).then_some(ground)
}

/// Put the body at `to` as it is, without lifting it to the ground.
pub(super) fn put(game: &Game, ped: &Value, to: [f32; 3]) -> bool {
    game.run(
        native!("SET_ENTITY_COORDS_NO_OFFSET"),
        &[
            ped.clone(),
            place(to),
            json!(true),
            json!(false),
            json!(false),
            json!(0.0),
        ],
    )
}

/// Turn the body to `heading` (radians; the game takes degrees).
pub(super) fn face(game: &Game, ped: &Value, heading: f32) -> bool {
    let degrees = heading.to_degrees().rem_euclid(360.0);
    game.run(
        native!("SET_ENTITY_HEADING"),
        &[ped.clone(), json!(degrees)],
    )
}

/// Make the body jump: a press kept for a roll that was refused, given back.
pub(super) fn jump(game: &Game, ped: &Value) -> bool {
    game.run(native!("TASK_JUMP"), &[ped.clone(), json!(false)])
}

/// Where the game has bone `bone` (an index of the body's skeleton) in the world.
pub(super) fn bone_in_world(game: &Game, ped: &Value, bone: usize) -> Option<[f32; 3]> {
    let at = game.vector(
        native!("GET_WORLD_POSITION_OF_ENTITY_BONE"),
        &[ped.clone(), json!(bone)],
    )?;
    at.iter().all(|axis| axis.is_finite()).then_some(at)
}

/// The skeleton's index of the head, by its tag.
pub(super) fn head_bone(game: &Game, ped: &Value) -> Option<usize> {
    let index = game.int(
        native!("GET_PED_BONE_INDEX"),
        &[ped.clone(), json!(HEAD_TAG)],
    )?;
    usize::try_from(index).ok()
}
