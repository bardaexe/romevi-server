// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game systems that open with a key of the game's: off, the action that opens it is
//! disabled every frame (`DISABLE_CONTROL_ACTION` lasts one frame), as the game UI for resources
//! holds the phone while a menu is open. The story's character wheel is disabled on every server
//! ([`ALWAYS_OFF`]): it is no game system a server or a resource can turn on. Its key is read first
//! (`crate::gameui::key_held`), for the characters resources offer (`crate::gameui`'s switcher).

use std::sync::Mutex;

use romevi_session::features::Features;
use serde_json::{Value, json};

use crate::game::natives::NamedNative;
use crate::game::{Game, native};

/// The control group the player's own actions are read in.
const PLAYER_CONTROLS: u32 = 0;

/// The game's actions, each the joaat hash of its name (`INPUT_PHONE` and the rest), as the
/// game's control table names them.
/// `INPUT_PHONE`: takes the phone out.
pub(super) const PHONE: u32 = 0x4CF8_71D0;
/// `INPUT_PHONE_CAMERA_TAP`: the phone's camera.
pub(super) const PHONE_CAMERA: u32 = 0x360F_061B;
/// `INPUT_OPEN_WHEEL_MENU`: the weapon wheel.
pub(super) const WEAPON_WHEEL: u32 = 0xAC4B_D4F1;
/// `INPUT_SHOW_SWITCH_CHARACTER`: shows the story's character switch (right on the D-pad, held).
/// Moving in it is another action, `INPUT_SWITCH_CHARACTER`. `INPUT_CHARACTER_WHEEL` is in the game's
/// table too, but no button raises it and no script reads it.
pub(super) const CHARACTER_SWITCH: u32 = 0xF72F_6DE8;
/// `INPUT_OPEN_EMOTE_WHEEL`: the emote wheel.
pub(super) const EMOTE_WHEEL: u32 = 0xE2B5_57A3;

/// Each key by the name its log line gives it (a game system's setting's name, but for
/// [`ALWAYS_OFF`]), with the action it opens.
pub(super) const CONTROLS: [(&str, u32); 5] = [
    ("phone", PHONE),
    ("phone_camera", PHONE_CAMERA),
    ("weapon_wheel", WEAPON_WHEEL),
    ("character_wheel", CHARACTER_SWITCH),
    ("emote_wheel", EMOTE_WHEEL),
];

/// The keys disabled on every server, whatever the switches: switching the story's characters
/// has no meaning on a server.
pub(super) const ALWAYS_OFF: [&str; 1] = ["character_wheel"];

/// The switches that were off when last logged: a change is logged once.
static LOGGED: Mutex<Option<Vec<&'static str>>> = Mutex::new(None);

/// Whether key `name` is off: always for [`ALWAYS_OFF`], else as its game system says.
fn is_off(features: &Features, name: &str) -> bool {
    ALWAYS_OFF.contains(&name) || !features.system(name)
}

/// The names of the keys that are off.
pub(super) fn off(features: &Features) -> Vec<&'static str> {
    CONTROLS
        .iter()
        .filter(|(name, _)| is_off(features, name))
        .map(|(name, _)| *name)
        .collect()
}

/// The actions to disable this frame: one per key that is off.
pub(super) fn disabled(features: &Features) -> impl Iterator<Item = u32> + '_ {
    CONTROLS
        .iter()
        .filter(|(name, _)| is_off(features, name))
        .map(|(_, action)| *action)
}

/// Whether the actions beside `action` are disabled with it. The character switch is alone: its
/// button on a pad is also the menus' and the phone's right.
fn related(action: u32) -> bool {
    action != CHARACTER_SWITCH
}

/// The natives this frame runs for `features`, with their arguments.
pub(super) fn calls(features: &Features) -> Vec<(&'static NamedNative, Vec<Value>)> {
    disabled(features)
        .map(|action| {
            (
                native!("DISABLE_CONTROL_ACTION"),
                vec![
                    json!(PLAYER_CONTROLS),
                    json!(action),
                    json!(related(action)),
                ],
            )
        })
        .collect()
}

/// The log's line for the key systems that are off.
pub(super) fn line(off: &[&str]) -> String {
    let on: Vec<&str> = CONTROLS
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !off.contains(name))
        .collect();
    let list = |names: Vec<&str>| {
        if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        }
    };
    format!(
        "systems: keys disabled: {}; keys left to the game: {}",
        list(off.to_vec()),
        list(on)
    )
}

/// Whether the character switch's key is down. A disabled action reads as up, and the last frame
/// disabled it: it is enabled for the question, and disabled again right after ([`calls`]).
fn switch_key(game: &Game) -> bool {
    let switch = [json!(PLAYER_CONTROLS), json!(CHARACTER_SWITCH)];
    let enable = [switch[0].clone(), switch[1].clone(), json!(false)];
    game.run(native!("ENABLE_CONTROL_ACTION"), &enable);
    game.bool(native!("IS_CONTROL_PRESSED"), &switch)
}

/// Once a frame in free roam: disable the actions of the systems that are off.
pub(super) fn tick(game: &Game, features: &Features) {
    crate::gameui::key_held(switch_key(game));
    for (native, args) in calls(features) {
        game.run(native, &args);
    }
    let now_off = off(features);
    if let Ok(mut logged) = LOGGED.lock()
        && logged.as_ref() != Some(&now_off)
    {
        tracing::info!("{}", line(&now_off));
        *logged = Some(now_off);
    }
}

/// The session ended: the next server's switches are logged again.
pub(super) fn clear() {
    crate::gameui::key_held(false);
    if let Ok(mut logged) = LOGGED.lock() {
        *logged = None;
    }
}
