// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own prompts for its player actions (calling a personal vehicle, a trunk's loadout,
//! robbing, picking up, resting on a bench, ...), one game system each (`vehicle_call_prompt`,
//! `trunk_prompt`, ...: [`PROMPTS`]). Off, each of its actions is switched off with
//! `_MODIFY_PLAYER_UI_PROMPT` on the change and again every [`super::law::LAW_EVERY`], since
//! the game's own scripts may switch it back; turned on again, each is switched on once and then
//! left alone. A system never turned off is never touched, so a server that leaves them on
//! changes nothing.
//! What was told stays told from one session to the next, as the law's: the next server's on
//! gives an action back.
//!
//! The actions are the game's own ids for them, as its data and its scripts name them. Which
//! value of the native's last argument switches an action off is not checked in the game
//! ([`OFF`]): the natives table names that argument `disabled`. If a prompt that is off still
//! shows, or one turned on again stays away, the value is the other way round. The first use is
//! logged with that note.

use std::sync::Mutex;
use std::time::Instant;

use romevi_session::features::Features;
use serde_json::json;

use super::law::{Told, due};
use crate::game::{Game, native};

/// The native's last argument for an action switched off. Needs checking in the game.
pub(super) const OFF: bool = true;

/// The native's third argument, as the game's own scripts pass it when they switch an action.
/// What it chooses is not known.
const PROMPT_MODE: i32 = 0;

/// Each prompt system by its setting's name, with the game's ids of the actions it switches.
pub(super) const PROMPTS: [(&str, &[u32]); 20] = [
    (
        "vehicle_call_prompt",
        &[0x00E7_5FEE, 0x9AF2_5B12, 0x7E51_FE40],
    ),
    ("trunk_prompt", &TRUNK),
    ("rob_prompt", &[0x65F8_B695, 0xB609_31BC]),
    ("loot_prompt", &[0xD1E3_A38C]),
    (
        "pickup_prompt",
        &[
            0x35BF_351F,
            0xA5A6_6C8F,
            0xCBEA_2BF0,
            0xFCF9_E410,
            0xEA19_BAA0,
        ],
    ),
    ("seat_rest_prompt", &[0x7F7B_4B54, 0x8C95_5209, 0xC1E6_D780]),
    (
        "order_food_prompt",
        &[0x9E58_5770, 0xC154_F426, 0xC77E_AB7C],
    ),
    ("tip_prompt", &[0xC430_8FF9]),
    ("lift_prompt", &[0xF4CA_BB9A]),
    ("hold_hands_prompt", &[0x4C0F_8A00]),
    ("restrain_prompt", &[0xAC0E_A196]),
    ("talk_prompt", &[0xDCD2_ACDB]),
    ("hail_prompt", &[0x18AC_C7D2]),
    ("pick_lock_prompt", &[0xD935_E0B4]),
    ("clone_key_prompt", &[0x0E90_DF14]),
    ("revive_prompt", &[0x48D9_CA96, 0x6EBE_30C4, 0xE5F6_BCCB]),
    ("surrender_prompt", &[0x328A_DB2A]),
    ("hand_over_weapon_prompt", &[0x0BD9_4648]),
    ("photo_studio_prompt", &[0x2778_2D1E]),
    ("security_system_prompt", &[0x8784_FAD6, 0x8E57_A4CF]),
];

/// A trunk's actions: its loadout, the long guns, its storage, stowing, removing and clearing.
const TRUNK: [u32; 13] = [
    0x1A3D_21D8,
    0xE729_8C29,
    0xC325_465F,
    0x28CD_1AB0,
    0x021B_BFDF,
    0x285D_ACD9,
    0x3BEE_FFF5,
    0x4633_C228,
    0x8FD8_E928,
    0x9810_824C,
    0xAA94_2331,
    0xD848_00EA,
    0xE516_B758,
];

/// What this game last told for each prompt system, in [`PROMPTS`]' order.
static TOLD: Mutex<[Told; PROMPTS.len()]> = Mutex::new([None; PROMPTS.len()]);

/// The native's last argument for an action that is to be `on`.
pub(super) fn switch_argument(on: bool) -> bool {
    if on { !OFF } else { OFF }
}

/// The log's line when prompt system `name` is told `on` after `told`; none when it is only
/// told again.
pub(super) fn line(name: &str, on: bool, told: Told) -> Option<String> {
    if told.is_some_and(|(was, _)| was == on) {
        return None;
    }
    let state = if on { "on" } else { "off" };
    let note = if told.is_none() {
        " (which value of _MODIFY_PLAYER_UI_PROMPT's last argument switches an action off is \
         unchecked in the game)"
    } else {
        ""
    };
    Some(format!("systems: {name} {state}{note}"))
}

/// Once a frame in free roam: switch the actions of each prompt system that is due.
pub(super) fn tick(game: &Game, features: &Features, now: Instant) {
    let Ok(mut told) = TOLD.lock() else {
        return;
    };
    let player = game.int(native!("PLAYER_ID"), &[]).unwrap_or(0);
    for (index, (name, actions)) in PROMPTS.iter().enumerate() {
        let on = features.system(name);
        let last = told[index];
        if !due(last, on, now) {
            continue;
        }
        if let Some(line) = line(name, on, last) {
            tracing::info!("{line}");
        }
        switch(game, player, actions, on);
        told[index] = Some((on, now));
    }
}

/// Switch `actions` of the game's `player` on or off.
fn switch(game: &Game, player: i64, actions: &[u32], on: bool) {
    for action in actions {
        game.run(
            native!("_MODIFY_PLAYER_UI_PROMPT"),
            &[
                json!(player),
                json!(action),
                json!(PROMPT_MODE),
                json!(switch_argument(on)),
            ],
        );
    }
}

/// Leaving the server for another: each prompt switched off is switched on again and forgotten.
pub(super) fn leave(game: &Game) {
    let Ok(mut told) = TOLD.lock() else {
        return;
    };
    let player = game.int(native!("PLAYER_ID"), &[]).unwrap_or(0);
    for (index, (_, actions)) in PROMPTS.iter().enumerate() {
        if matches!(told[index].take(), Some((false, _))) {
            switch(game, player, actions, true);
        }
    }
}

/// Whether a prompt is switched off for a server.
pub(super) fn holds() -> bool {
    TOLD.lock()
        .is_ok_and(|told| told.iter().any(|told| matches!(told, Some((false, _)))))
}
