// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Every `ROMEVI_` variable the in-game code names, and whether a player's game has what it is
//! for. A variable that is not here fails the test, so nothing a player is promised can hang on a
//! switch that is off without anybody noticing: the game hooks did until 2026-12-25, and no shot
//! reached a server.
use std::collections::BTreeSet;
use std::path::Path;

use super::{GAME_HOOKS, SWITCHES};

/// Features a player has: on unless the variable says otherwise.
const ON: [&str; 13] = [
    "ROMEVI_BODY_POSE_HOOKS",
    "ROMEVI_COOP_GUEST_ACTORS",
    GAME_HOOKS,
    "ROMEVI_GAME_PHONE",
    "ROMEVI_JOIN_HOLD",
    // A server is joined from single player without a restart.
    "ROMEVI_JOIN_IN_PLACE",
    "ROMEVI_KEY_PROMPTS",
    "ROMEVI_NUI_H264",
    "ROMEVI_DRAWING_LAYER",
    "ROMEVI_PAGES_STRICT_HANDLES",
    "ROMEVI_PROXIMITY_VOICE",
    "ROMEVI_SERVER_RADIO",
    "ROMEVI_TELEMETRY",
];

/// What the launcher, the runtime or the framework itself hands over at every start that needs it.
const GIVEN: [&str; 18] = [
    "ROMEVI_ASSETS_DIR",
    "ROMEVI_ASSETS_DRIVE",
    "ROMEVI_CLIENT_DLL",
    "ROMEVI_GUARD_COUNTERS",
    "ROMEVI_GUARD_PIPE",
    "ROMEVI_HOME",
    "ROMEVI_KEPT_LINK",
    "ROMEVI_LAUNCHER_",
    "ROMEVI_LAUNCHER_PIPE",
    "ROMEVI_LAUNCHER_SECRET",
    "ROMEVI_MOD_HOME",
    "ROMEVI_NUI_HOST",
    "ROMEVI_OVERLAY_COMPACT",
    "ROMEVI_PAPER_WHITE",
    "ROMEVI_SCRIPT_PLUGIN",
    "ROMEVI_SERVER",
    "ROMEVI_SERVER_WORLD",
    // The launcher's start line sets it for every start into a server.
    "ROMEVI_SWITCH_IN_PLACE",
];

/// Off in a player's game on purpose: logs, trials, and values that only change how something is
/// done. No released feature may need one of these.
const OFF: [&str; 25] = [
    "ROMEVI_ASR_MODEL",
    "ROMEVI_ASR_PYTHON",
    // Kinds of streamed files not proven in the game yet; the guide says so.
    "ROMEVI_ASSETS_TRY",
    // The steps that light and sound a siren on a copy: to be seen in the game first.
    "ROMEVI_COPY_SIRENS",
    "ROMEVI_GFX_PROBE",
    "ROMEVI_KEYS_LOG",
    // Every line pages write to their console, for who makes them.
    "ROMEVI_NUI_CONSOLE",
    "ROMEVI_NUI_STATS",
    // Recordings of the in-game functions, for who makes them.
    "ROMEVI_SCRIPT_PROFILE",
    "ROMEVI_SCREENS_TRACE",
    // Other players' ways into and out of a seat: to be seen in the game first.
    "ROMEVI_SEAT_WAYS",
    "ROMEVI_OCCLUSION_BAKE",
    "ROMEVI_OCCLUSION_SEE_THROUGH",
    "ROMEVI_PAUSE_PROBE",
    "ROMEVI_PHONE_CONTACTS_DIAGNOSTIC",
    "ROMEVI_POPULATION_AT_SOURCE",
    "ROMEVI_PROMPTS_TRACE",
    "ROMEVI_TTS_PYTHON",
    "ROMEVI_TTS_REFERENCE",
    "ROMEVI_TTS_REFERENCE_TEXT_FILE",
    "ROMEVI_TTS_ROOT",
    "ROMEVI_UI_POSITION_PROMPTS",
    // How the copies of vehicles were moved before they were pushed by velocity.
    "ROMEVI_VEHICLE_PLACEMENT",
    "ROMEVI_WORLD_PROBE",
    "ROMEVI_PIN_WRITE",
];

/// Set to their default and read by nothing any more.
const UNREAD: [&str; 5] = [
    "ROMEVI_COMPANION_INTERACTION",
    "ROMEVI_COMPANION_VOICE",
    "ROMEVI_COOP_FULL_PED",
    "ROMEVI_COOP_SCRIPT_THREAD",
    "ROMEVI_COOP_WALK",
];

/// Only tests name them.
const TESTS: [&str; 8] = [
    "ROMEVI_GAME_IMAGE",
    "ROMEVI_LAUNCHER_TEST_SECRET",
    "ROMEVI_LIVE_SERVER",
    "ROMEVI_NUI_TEST_SETTING",
    "ROMEVI_SCREEN_IN",
    "ROMEVI_SCREEN_OUT",
    "ROMEVI_TEST_FOLDER",
    "ROMEVI_TEST_STAND_IN",
];

/// The crates that run in or beside the game.
const IN_GAME: [&str; 7] = [
    "romevi-abi",
    "romevi-client",
    "romevi-game",
    "romevi-nui",
    "romevi-prompts",
    "romevi-script-loader",
    "romevi-script-plugin",
];

const PREFIX: &str = "ROMEVI_";
/// This list, which names every one of them itself.
const THIS_FILE: &str = "switches_tests.rs";

/// The names in quotes that start with `ROMEVI_` in every source file under `folder`.
fn named_under(folder: &Path, names: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            named_under(&path, names);
        } else if path.extension().is_some_and(|extension| extension == "rs")
            && !path.ends_with(THIS_FILE)
        {
            let text = std::fs::read_to_string(&path).unwrap();
            names.extend(
                text.split('"')
                    .filter(|piece| piece.len() > PREFIX.len() && piece.starts_with(PREFIX))
                    .filter(|piece| {
                        piece.bytes().all(|byte| {
                            byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_'
                        })
                    })
                    .map(str::to_owned),
            );
        }
    }
}

#[test]
fn every_variable_of_the_in_game_code_is_known_with_what_a_player_gets() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut named = BTreeSet::new();
    for name in IN_GAME {
        named_under(&crates.join(name).join("src"), &mut named);
    }
    let known: BTreeSet<String> = [&ON[..], &GIVEN, &OFF, &UNREAD, &TESTS]
        .concat()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let new: Vec<_> = named.difference(&known).collect();
    let gone: Vec<_> = known.difference(&named).collect();
    assert!(new.is_empty(), "say here what a player gets: {new:?}");
    assert!(gone.is_empty(), "nothing names these any more: {gone:?}");
}

#[test]
fn what_a_player_is_promised_is_on_and_only_trials_are_off() {
    for (name, default) in SWITCHES {
        let expected = if OFF.contains(&name) { "0" } else { "1" };
        assert_eq!(default, expected, "{name}");
    }
}
