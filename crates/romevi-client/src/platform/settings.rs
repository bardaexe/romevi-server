// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the framework's parts read from the environment, settled once at attach.
//!
//! The launcher sets `ROMEVI_*`, and the session, Lua and voice crates read the same names. At
//! attach the framework fills in what the launcher left out: each feature switch's default, the
//! local voice settings from `client-settings.json` in the ROME VI home folder, and where the Lua
//! runtime is.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Feature switches and their defaults.
pub const SWITCHES: [(&str, &str); 16] = [
    ("ROMEVI_COOP_GUEST_ACTORS", "1"),
    ("ROMEVI_COOP_FULL_PED", "1"),
    ("ROMEVI_COOP_SCRIPT_THREAD", "1"),
    ("ROMEVI_COOP_WALK", "1"),
    ("ROMEVI_COMPANION_INTERACTION", "1"),
    (PROXIMITY_VOICE, "1"),
    ("ROMEVI_COMPANION_VOICE", "1"),
    // The hooks on damage, explosions, fires, projectiles and shots (`romevi_game::hooks`): without
    // them no shot, hit or explosion of the player reaches the server. `0` leaves the game
    // unpatched there, for comparing.
    (GAME_HOOKS, "1"),
    // The hooks that show other players' bodies as their games drew them
    // (`romevi_game::pose`); `0` leaves the game unpatched there, and stand-ins animate
    // themselves.
    (BODY_POSE_HOOKS, "1"),
    // Strict handle checks in the pages' sandbox (`romevi_nui::launch::Options::strict_handles`).
    (PAGES_STRICT_HANDLES, "1"),
    // The game's key prompts show the player's own keys (`crate::prompts`); `0` leaves the
    // runtime's prompts as they are.
    (KEY_PROMPTS, "1"),
    // The game's own phone for server resources (`crate::world::phone`); `0` leaves the phone
    // as the game has it.
    (GAME_PHONE, "1"),
    // The Contacts diagnostic: the stock Contacts app is left to the game and logged when it
    // opens (`crate::world::phone`). For the owner's test runs only.
    (PHONE_CONTACTS_DIAGNOSTIC, "0"),
    // Every interaction at a place is a button prompt rather than the game's interaction
    // (`crate::gameui`): for trying which looks right.
    (crate::gameui::POSITION_PROMPTS, "0"),
    // The join hold: the game's loading screen held until the player stands at the spawn, the
    // framework's UI hidden until then (`crate::frame::join_hold`); `0` lets the game take its
    // screen down itself, for comparing in the game.
    (JOIN_HOLD, "1"),
    // A server is joined from single player in the running game (`crate::frame::switch`); `0` always
    // restarts the game for it, for comparing the two. Not shown to players.
    (JOIN_IN_PLACE, "1"),
];

/// The development switch of joining from single player in the running game: on unless it says `0`.
pub const JOIN_IN_PLACE: &str = "ROMEVI_JOIN_IN_PLACE";

/// The development switch of the join hold: on unless it says `0`.
pub const JOIN_HOLD: &str = "ROMEVI_JOIN_HOLD";

/// The switch that puts the phone's hooks in for the resources' apps: on unless the launcher
/// turns it off.
pub const GAME_PHONE: &str = "ROMEVI_GAME_PHONE";

/// The developer switch of the Contacts diagnostic: off unless the launcher turns it on.
pub const PHONE_CONTACTS_DIAGNOSTIC: &str = "ROMEVI_PHONE_CONTACTS_DIAGNOSTIC";

/// The switch that installs the game hooks. On unless the launcher turns it off.
pub const GAME_HOOKS: &str = "ROMEVI_GAME_HOOKS";

/// The switch that places the body pose hooks at attach. On unless the launcher turns it off.
pub const BODY_POSE_HOOKS: &str = "ROMEVI_BODY_POSE_HOOKS";

/// The switch that keeps strict handle checks on the page host (`romevi-nui.exe`): `1`, as its
/// sandbox has them; `0` turns them off, for graphics drivers that crash the host with them.
pub const PAGES_STRICT_HANDLES: &str = "ROMEVI_PAGES_STRICT_HANDLES";

/// The switch that has the framework draw the game's key prompts (`crate::prompts`).
pub const KEY_PROMPTS: &str = "ROMEVI_KEY_PROMPTS";

/// `1` logs the keys in-game functions see and the reports they send ([`keys_log`]).
pub const KEYS_LOG: &str = "ROMEVI_KEYS_LOG";

/// `1` logs the game's script render targets and the textures it views ([`screens_trace`]).
pub const SCREENS_TRACE: &str = "ROMEVI_SCREENS_TRACE";

/// `1` has the pages count and log their numbers, the host's and the game's ([`pages_stats`]).
pub const PAGES_STATS: &str = "ROMEVI_NUI_STATS";

/// `1` puts the copies of other games' vehicles in place each frame, as before they were pushed
/// by velocity ([`vehicle_placement`]): for comparing the two in the game.
pub const VEHICLE_PLACEMENT: &str = "ROMEVI_VEHICLE_PLACEMENT";

/// Local voice settings `client-settings.json` may hold.
pub const VOICE: [&str; 6] = [
    "ROMEVI_ASR_MODEL",
    "ROMEVI_ASR_PYTHON",
    "ROMEVI_TTS_PYTHON",
    "ROMEVI_TTS_REFERENCE",
    "ROMEVI_TTS_REFERENCE_TEXT_FILE",
    "ROMEVI_TTS_ROOT",
];

/// The Lua runtime the framework loads, beside this DLL.
pub const LUA_PLUGIN: &str = "romevi-lua.dll";
const LUA_PLUGIN_VARIABLE: &str = "ROMEVI_SCRIPT_PLUGIN";
pub const SETTINGS_FILE: &str = "client-settings.json";
const SETTINGS_LIMIT: u64 = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{SETTINGS_FILE} is larger than {SETTINGS_LIMIT} bytes")]
    TooLarge,
    #[error("{SETTINGS_FILE} could not be read: {0}")]
    Read(#[from] std::io::Error),
    #[error("{SETTINGS_FILE} is not a JSON object of strings: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{SETTINGS_FILE} has an unsupported setting: {0}")]
    Unsupported(String),
}

/// The values to set: everything here the launcher's environment (`get`) does not already hold
/// validly. A switch must be `0` or `1`; anything else gets its default.
pub fn resolve(
    get: impl Fn(&str) -> Option<String>,
    voice: &BTreeMap<String, String>,
    dll_dir: Option<&Path>,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (name, default) in SWITCHES {
        if !get(name).is_some_and(|v| v == "0" || v == "1") {
            out.insert(name.to_string(), default.to_string());
        }
    }
    for name in VOICE {
        // The launcher's environment wins over the file.
        if get(name).is_none()
            && let Some(value) = voice.get(name)
        {
            out.insert(name.to_string(), value.clone());
        }
    }
    if get(LUA_PLUGIN_VARIABLE).is_none()
        && let Some(dir) = dll_dir
    {
        out.insert(
            LUA_PLUGIN_VARIABLE.into(),
            dir.join(LUA_PLUGIN).display().to_string(),
        );
    }
    out
}

/// Read the voice settings from `home`: a JSON object of voice setting names to strings. A
/// missing file is no settings.
pub fn voice_settings(home: &Path) -> Result<BTreeMap<String, String>, Error> {
    let path = home.join(SETTINGS_FILE);
    match std::fs::metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(error.into()),
        Ok(meta) if meta.len() > SETTINGS_LIMIT => return Err(Error::TooLarge),
        Ok(_) => {}
    }
    parse_voice(&std::fs::read_to_string(path)?)
}

pub fn parse_voice(text: &str) -> Result<BTreeMap<String, String>, Error> {
    let values: BTreeMap<String, String> = serde_json::from_str(text)?;
    if let Some(key) = values.keys().find(|key| !VOICE.contains(&key.as_str())) {
        return Err(Error::Unsupported(key.clone()));
    }
    Ok(values)
}

/// The ROME VI home folder the launcher passes.
pub fn home() -> Option<PathBuf> {
    std::env::var_os("ROMEVI_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

// Every other module reads the environment through the functions below. Each reads when it is
// called, as the module did before; the ones that keep what they read say so.

/// A setting's value, when it is set (and is text).
pub fn text(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// A switch that is on only when it says `1`.
pub fn switch(name: &str) -> bool {
    std::env::var(name).as_deref() == Ok("1")
}

/// A setting that names a file.
pub fn path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

/// This DLL, as the runtime that loaded it names it.
pub fn client_dll() -> Option<PathBuf> {
    std::env::var_os("ROMEVI_CLIENT_DLL").map(PathBuf::from)
}

/// The page host (`romevi-nui.exe`) to start instead of the one beside this DLL.
pub fn nui_host() -> Option<PathBuf> {
    std::env::var_os("ROMEVI_NUI_HOST").map(PathBuf::from)
}

/// The server the launcher chose.
pub fn server() -> Option<String> {
    std::env::var("ROMEVI_SERVER").ok()
}

/// The world of the server the launcher chose, when it names one.
pub fn server_world() -> Option<String> {
    std::env::var("ROMEVI_SERVER_WORLD").ok()
}

/// Whether the server's own radio station plays in cars tuned to it (`ROMEVI_SERVER_RADIO`, on
/// unless `0`).
pub fn server_radio() -> bool {
    std::env::var("ROMEVI_SERVER_RADIO").map_or(true, |value| value != "0")
}

/// Whether other players are drawn (`ROMEVI_COOP_GUEST_ACTORS`, on unless `0`). Read once.
pub fn guests() -> bool {
    static GUESTS: OnceLock<bool> = OnceLock::new();
    *GUESTS.get_or_init(|| std::env::var("ROMEVI_COOP_GUEST_ACTORS").map_or(true, |v| v != "0"))
}

/// Whether the keys log is on (`ROMEVI_KEYS_LOG=1`): each key going down or up as the input poll
/// sees it, each report an in-game function sends the server, and the keys a page let go of.
/// Read once.
pub fn keys_log() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch(KEYS_LOG))
}

/// Whether the screens' trace is on (`ROMEVI_SCREENS_TRACE=1`): every script render target the
/// game makes, puts on an entity (with the entity's model and place) and lets go, with its
/// cells as they came, and every render-target texture the game views. How a developer finds
/// which models carry a screen, and how its in-game checks are run. Read once.
pub fn screens_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch(SCREENS_TRACE))
}

/// Whether the pages' numbers are on (`ROMEVI_NUI_STATS=1`): the host logs its pictures and
/// where their time goes, and the game its polls, presents, uploads, callbacks and the host's
/// processor time, every 5 seconds. Read once.
pub fn pages_stats() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch(PAGES_STATS))
}

/// Whether the copies of other games' vehicles are put in place each frame
/// (`ROMEVI_VEHICLE_PLACEMENT=1`) instead of pushed by velocity. Read once.
pub fn vehicle_placement() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch(VEHICLE_PLACEMENT))
}

/// The developer switch of the ways into and out of a vehicle's seat, not seen in the game yet.
pub const SEAT_WAYS: &str = "ROMEVI_SEAT_WAYS";

/// Whether other players' stand-ins get into and out of a vehicle with the game's own animation
/// (`ROMEVI_SEAT_WAYS=1`) instead of being put in the seat. Read once.
pub fn seat_ways() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| switch(SEAT_WAYS))
}

/// The developer switch of the sirens on copies, not seen in the game yet.
pub const COPY_SIRENS: &str = "ROMEVI_COPY_SIRENS";

/// Whether a copy's siren is switched on with the steps for a car nobody of this game drives
/// (`ROMEVI_COPY_SIRENS=1`, `crate::world::vehicles`' `siren`) instead of the game's plain
/// siren switch. Read once.
pub fn copy_sirens() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| switch(COPY_SIRENS))
}

/// The developer switch of the population refused where the game makes it
/// (`romevi_game::hooks::population`): unset or `0`, nothing is patched.
pub const POPULATION_AT_SOURCE: &str = "ROMEVI_POPULATION_AT_SOURCE";

/// What the population at the source does, by the switch's value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopulationMode {
    /// `observe`: the calls are replaced and only count.
    Observe,
    /// `empty`: also refuse in an empty routing bucket or at a density of 0.
    Empty,
    /// `cells`: also refuse in cells of the streets that are not this game's.
    Cells,
}

impl PopulationMode {
    /// The switch's value that names it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Observe => "observe",
            Self::Empty => "empty",
            Self::Cells => "cells",
        }
    }

    /// The mode a value of the switch names; none for unset, `0`, or a value it does not know
    /// (`Err` with that value).
    pub fn parse(value: Option<&str>) -> Result<Option<Self>, String> {
        match value.map(str::trim) {
            None | Some("") | Some("0") => Ok(None),
            Some("observe") => Ok(Some(Self::Observe)),
            Some("empty") => Ok(Some(Self::Empty)),
            Some("cells") => Ok(Some(Self::Cells)),
            Some(other) => Err(other.to_owned()),
        }
    }
}

/// The population at the source's mode (`ROMEVI_POPULATION_AT_SOURCE`), none when off. A value
/// it does not know is off, and logged once. Read once.
pub fn population_at_source() -> Option<PopulationMode> {
    static MODE: OnceLock<Option<PopulationMode>> = OnceLock::new();
    *MODE.get_or_init(|| {
        PopulationMode::parse(text(POPULATION_AT_SOURCE).as_deref()).unwrap_or_else(|value| {
            tracing::warn!(
                "population at source: {POPULATION_AT_SOURCE}={value} is not observe, empty or cells; off"
            );
            None
        })
    })
}

/// Whether voice is on as the game was started (`ROMEVI_PROXIMITY_VOICE`, on unless the launcher
/// says `0`); the launcher's live settings decide from then on (`crate::voice`).
pub fn proximity_voice() -> bool {
    switch(PROXIMITY_VOICE)
}

/// The switch that turns voice on at the game's start.
pub const PROXIMITY_VOICE: &str = "ROMEVI_PROXIMITY_VOICE";

/// Whether this game may switch servers in place: the launcher sets it for every online start, and a
/// game that joined its server from single player may. Else every switch restarts the game.
pub fn switch_in_place() -> bool {
    switch(SWITCH_IN_PLACE) || super::host::joined_here()
}

/// The switch for switching servers in place (`1`).
pub const SWITCH_IN_PLACE: &str = "ROMEVI_SWITCH_IN_PLACE";

/// Whether the page host keeps strict handle checks: the player's switch, on unless it says `0`.
pub fn pages_strict_handles() -> bool {
    std::env::var(PAGES_STRICT_HANDLES).as_deref() != Ok("0")
}

/// The switch of the framework's drawing layer: `0` turns it off. The launcher sets it for a
/// safe start after the game failed to start several times in a row: nothing of the framework
/// is drawn over the game (pages, pages in the world, notices, the voice's sign),
/// and the pages' host is never started.
pub const DRAWING_LAYER: &str = "ROMEVI_DRAWING_LAYER";

/// The drawing layer is off: settled at attach ([`settle_drawing_layer`]).
static DRAWING_LAYER_OFF: AtomicBool = AtomicBool::new(false);

/// Whether the drawing layer is on for a value of [`DRAWING_LAYER`]: on unless it says `0`.
pub fn drawing_layer_from(value: Option<&str>) -> bool {
    value != Some("0")
}

/// Read [`DRAWING_LAYER`] once, at attach; true when the layer is on.
pub fn settle_drawing_layer() -> bool {
    let on = drawing_layer_from(text(DRAWING_LAYER).as_deref());
    DRAWING_LAYER_OFF.store(!on, Ordering::Release);
    on
}

/// Whether the framework draws over the game and starts the pages' host ([`DRAWING_LAYER`]).
pub fn drawing_layer() -> bool {
    !DRAWING_LAYER_OFF.load(Ordering::Acquire)
}

/// For tests: turn the drawing layer on or off.
#[cfg(test)]
pub fn set_drawing_layer(on: bool) {
    DRAWING_LAYER_OFF.store(!on, Ordering::Release);
}

#[cfg(test)]
#[path = "switches_tests.rs"]
mod switches_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drawing_layer_is_on_unless_it_says_zero() {
        assert!(drawing_layer_from(None));
        assert!(drawing_layer_from(Some("1")));
        assert!(drawing_layer_from(Some("yes")));
        assert!(!drawing_layer_from(Some("0")));
    }

    #[test]
    fn fills_in_only_what_the_launcher_left_out() {
        let env = |name: &str| match name {
            "ROMEVI_COOP_WALK" => Some("0".to_string()),
            "ROMEVI_PROXIMITY_VOICE" => Some("yes".to_string()), // not 0/1: the default replaces it
            _ => None,
        };
        let out = resolve(env, &BTreeMap::new(), Some(Path::new("C:/fw")));
        assert!(!out.contains_key("ROMEVI_COOP_WALK"));
        assert_eq!(out["ROMEVI_PROXIMITY_VOICE"], "1");
        assert_eq!(
            out[GAME_HOOKS], "1",
            "the game hooks are on: without them nobody can hurt anybody"
        );
        assert_eq!(out[BODY_POSE_HOOKS], "1", "the body pose hooks are on");
        assert_eq!(out[JOIN_HOLD], "1", "the join hold is on");
        assert_eq!(out[JOIN_IN_PLACE], "1", "a join needs no restart");
        assert_eq!(
            out[PAGES_STRICT_HANDLES], "1",
            "the page host keeps strict handle checks unless turned off"
        );
        assert!(out["ROMEVI_SCRIPT_PLUGIN"].ends_with(LUA_PLUGIN));

        let launcher_chose_plugin =
            |name: &str| (name == LUA_PLUGIN_VARIABLE).then(|| "D:/lua.dll".to_string());
        assert!(
            !resolve(
                launcher_chose_plugin,
                &BTreeMap::new(),
                Some(Path::new("C:/fw"))
            )
            .contains_key(LUA_PLUGIN_VARIABLE)
        );
    }

    #[test]
    fn voice_settings_take_only_known_keys_and_the_environment_wins() {
        let voice =
            parse_voice(r#"{"ROMEVI_TTS_ROOT":"D:/tts","ROMEVI_ASR_MODEL":"D:/m"}"#).unwrap();
        let env = |name: &str| (name == "ROMEVI_ASR_MODEL").then(|| "E:/m".to_string());
        let out = resolve(env, &voice, None);
        assert_eq!(out["ROMEVI_TTS_ROOT"], "D:/tts");
        assert!(!out.contains_key("ROMEVI_ASR_MODEL"));
        assert!(matches!(
            parse_voice(r#"{"ROMEVI_CLIENT_DLL":"x"}"#),
            Err(Error::Unsupported(_))
        ));
        assert!(parse_voice(r#"{"ROMEVI_TTS_ROOT":1}"#).is_err());
    }

    #[test]
    fn the_population_switch_names_its_mode_or_is_off() {
        assert_eq!(PopulationMode::parse(None), Ok(None));
        assert_eq!(PopulationMode::parse(Some("0")), Ok(None));
        assert_eq!(PopulationMode::parse(Some("")), Ok(None));
        for mode in [
            PopulationMode::Observe,
            PopulationMode::Empty,
            PopulationMode::Cells,
        ] {
            assert_eq!(PopulationMode::parse(Some(mode.name())), Ok(Some(mode)));
        }
        assert_eq!(
            PopulationMode::parse(Some(" cells ")),
            Ok(Some(PopulationMode::Cells))
        );
        assert_eq!(PopulationMode::parse(Some("1")), Err("1".to_owned()));
    }
}
