// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's own ped and the screen, put back as a fresh game has them before the next
//! server's spawn: what resources may have changed through natives. The weapons are not taken
//! away: the table's only way (`_REMOVE_ALL_PED_WEAPONS_OF_CATEGORY`) takes a category whose
//! values still need finding in the game; the ammunition is taken.

use serde_json::{Value, json};

use crate::game::{Game, NamedNative, native};

/// A native and its arguments.
pub(crate) type Call = (&'static NamedNative, Vec<Value>);

/// No entity: the killer `SET_ENTITY_HEALTH` is told.
const NO_ENTITY: i64 = 0;
/// The script time scale the game runs at.
const NORMAL_TIME_SCALE: f32 = 1.0;
/// No armour.
const NO_ARMOUR: i64 = 0;

/// The calls that put `ped` back: full health (`health`, the ped's maximum, when read), no
/// armour or ammunition, no wanted level, not invincible, seen, solid, opaque, no tasks, clean,
/// attached to nothing.
pub(crate) fn ped_back(ped: &Value, health: Option<i64>) -> Vec<Call> {
    let mut calls = vec![
        (native!("_REMOVE_ALL_PED_AMMO"), vec![ped.clone()]),
        (
            native!("SET_PED_ARMOUR"),
            vec![ped.clone(), json!(NO_ARMOUR)],
        ),
        (native!("CLEAR_PLAYER_WANTED_LEVEL"), vec![ped.clone()]),
        (
            native!("SET_ENTITY_INVINCIBLE"),
            vec![ped.clone(), json!(false)],
        ),
        (
            native!("SET_ENTITY_VISIBLE"),
            vec![ped.clone(), json!(true)],
        ),
        (
            native!("SET_ENTITY_COLLISION"),
            vec![ped.clone(), json!(true), json!(true), json!(true)],
        ),
        (native!("RESET_ENTITY_ALPHA"), vec![ped.clone()]),
        (
            native!("CLEAR_PED_TASKS_IMMEDIATELY"),
            vec![ped.clone(), json!(false), json!(false)],
        ),
        (native!("CLEAR_PED_BLOOD_DAMAGE"), vec![ped.clone()]),
        (
            native!("DETACH_ENTITY"),
            vec![ped.clone(), json!(true), json!(true)],
        ),
    ];
    if let Some(health) = health.filter(|health| *health > 0) {
        calls.push((
            native!("SET_ENTITY_HEALTH"),
            vec![
                ped.clone(),
                json!(health),
                json!(NO_ENTITY),
                json!(false),
                json!(false),
            ],
        ));
    }
    calls
}

/// The calls that put the screen back: no script camera, no screen effect or time cycle, the
/// normal time scale, the focus on the player, no waypoint.
pub(crate) fn screen_back() -> Vec<Call> {
    vec![
        (
            native!("RENDER_SCRIPT_CAMS"),
            vec![
                json!(false),
                json!(false),
                json!(0),
                json!(true),
                json!(false),
                json!(0),
            ],
        ),
        (native!("ANIMPOSTFX_STOP_ALL"), Vec::new()),
        (native!("CLEAR_TIMECYCLE_MODIFIER"), Vec::new()),
        (native!("SET_TIME_SCALE"), vec![json!(NORMAL_TIME_SCALE)]),
        (native!("CLEAR_FOCUS"), Vec::new()),
        (native!("CLEAR_GPS_PLAYER_WAYPOINT"), Vec::new()),
    ]
}

/// Put the player's ped back.
pub(crate) fn leave(game: &Game) {
    let Some(ped) = game.ped() else {
        return;
    };
    let health = game.int(
        native!("GET_ENTITY_MAX_HEALTH"),
        &[ped.clone(), json!(false)],
    );
    for (native, args) in ped_back(&ped, health) {
        game.run(native, &args);
    }
}

/// Put the screen back.
pub(crate) fn screen(game: &Game) {
    for (native, args) in screen_back() {
        game.run(native, &args);
    }
}
