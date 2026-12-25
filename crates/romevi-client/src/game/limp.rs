// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Peds only the server moves (the copies of shared peds, the players' stand-ins) fall when the game that
//! owns them says so, and never by themselves.

use serde_json::{Value, json};

use super::{Game, native};

/// `SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE`: as the game has it for anyone...
const KNOCKED_OFF_AS_ANYONE: i32 = 0;
/// ...and never.
const NEVER_KNOCKED_OFF: i32 = 1;

/// Whether `ped` stays on its bike or bicycle whatever it runs into: one this game does not simulate falls
/// off only when the game that does says so.
pub(crate) fn hold_on(game: &Game, ped: &Value, holds: bool) {
    let state = if holds {
        NEVER_KNOCKED_OFF
    } else {
        KNOCKED_OFF_AS_ANYONE
    };
    game.run(
        native!("SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE"),
        &[ped.clone(), json!(state)],
    );
}

/// `ped` may go limp from now on, but not by a player's bump.
pub(crate) fn allow(game: &Game, ped: &Value) {
    game.run(
        native!("SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT"),
        &[ped.clone(), json!(false)],
    );
    game.run(native!("SET_PED_CAN_RAGDOLL"), &[ped.clone(), json!(true)]);
}

/// `ped` is knocked down.
pub(crate) fn fall(game: &Game, ped: &Value) {
    game.run(
        native!("TASK_KNOCKED_OUT"),
        &[ped.clone(), json!(0), json!(false)],
    );
}

/// `ped` gets up. The gentle clearing: the immediate one may free a limp ped's ragdoll while the game
/// still uses it.
pub(crate) fn get_up(game: &Game, ped: &Value) {
    game.run(
        native!("CLEAR_PED_TASKS"),
        &[ped.clone(), json!(false), json!(false)],
    );
}
