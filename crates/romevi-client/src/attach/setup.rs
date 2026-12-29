// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Attaching: the log, the environment the framework's parts read, the frame driver and the
//! hooks, all settled before the game starts. As a mod in single player nothing is placed until the
//! player joins a server; then the same parts ([`super::parts`]) go into the running game.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use romevi_abi::HostV1;
use romevi_game::guards::live;
use romevi_game::image::Image;
use romevi_game::natives::Verified;
use romevi_game::{frame, saves, script, story};

use crate::platform::host::Role;
use crate::platform::{parts_off, settings};

use super::parts;
use super::tick::{TICK, Tick, stopped, tick};

pub(super) fn attach(host: &HostV1) -> Result<(), String> {
    let home = settings::home();
    if let Some(home) = &home {
        crate::platform::log::init(home);
    }
    let image = Image::attach(host).map_err(|e| e.to_string())?;

    set_environment(home.as_deref());
    settle_drawing_layer();
    if crate::platform::host::current() != Role::Online {
        return idle();
    }
    // Answers the anti-cheat, when the launcher started one beside this game.
    crate::platform::guard::start();

    let verified = Verified::check(image);
    let missing = verified.missing();
    if !missing.is_empty() {
        tracing::warn!(
            "script natives missing in this game: {missing:?}; the features that use them stay off"
        );
    }
    *TICK.lock().map_err(|_| "tick state poisoned")? = Some(Tick::new(verified, false));
    frame::install(image, tick).map_err(|e| e.to_string())?;
    // A tick that keeps panicking ends the session, naming why.
    frame::on_stop(stopped);
    // A native that faults may hold the game's native lock: the game ends, naming it.
    romevi_game::natives::on_fault(crate::game::natives::native_fault);
    parts::at_start(image);
    // The programs of the server's mods, before the game begins and after ROME VI is in it.
    crate::mods::load_at_start();
    // Started last, after every patch is placed and before the game's first frame.
    load_natives();
    // The player's own overlay: the launcher is asked for it from here on, so that it opens over
    // the game's loading screens too.
    crate::pages::social::start();
    tracing::info!(
        "ROME VI attached: game {:#x} ({} bytes)",
        image.base,
        image.size
    );
    Ok(())
}

/// Single player, as a mod: not one patch is placed in the game and no script thread of the
/// framework's starts. Only the player's own overlay is there, once a launcher answers for it
/// ([`linked`]): at once when one started the game.
fn idle() -> Result<(), String> {
    if crate::platform::launcher::Link::of_game().is_ok() {
        linked();
    }
    tracing::info!("ROME VI is idle: single player is the game's own, and nothing is patched");
    Ok(())
}

/// In single player, the game has its link: the launcher is asked for the player's overlay, and for
/// the server they join from it.
pub(crate) fn linked() {
    crate::pages::social::start();
    crate::frame::switch::listen(place_in_the_running_game);
}

/// For a join from single player: place in the running game what a start into a server places before
/// it, the saves' part first and the frame driver last. Once a game run; asked again it gives the same
/// answer. An error says what could not be done: the join is a restart then.
fn place_in_the_running_game() -> Result<(), String> {
    static PLACED: Mutex<Option<Result<(), String>>> = Mutex::new(None);
    let mut placed = PLACED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(result) = placed.as_ref() {
        return result.clone();
    }
    let result = std::panic::catch_unwind(|| live::in_the_running_game(place_now))
        .unwrap_or_else(|_| Err("a part of the framework failed".into()));
    *placed = Some(result.clone());
    result
}

fn place_now() -> Result<(), String> {
    let image = Image::get().ok_or("the game is not known")?;
    let verified = Verified::check(image);
    if !verified.all(&story::REQUIRED) || !verified.all(&script::REQUIRED) {
        return Err("the natives a join needs are missing in this game".into());
    }
    parts::saves_first(image);
    saves::queue::install(image)?;
    if !saves::refused() {
        return Err("the story's saves cannot be held back".into());
    }
    // Until the server let the player in, their story goes on as it is.
    story::leave_alone(true);
    romevi_natives::load();
    romevi_game::natives::on_fault(crate::game::natives::native_fault);
    parts::in_the_running_game(image);
    if !romevi_game::hooks::starts::installed(image) {
        return Err("the story's script starts cannot be refused".into());
    }
    *TICK.lock().map_err(|_| "tick state poisoned")? = Some(Tick::new(verified, true));
    frame::on_stop(stopped);
    frame::install(image, tick).map_err(|error| error.to_string())
}

/// Free roam refuses the game's later script starts, hooks or not.
pub(super) fn watch_script_starts(image: &Image) {
    if romevi_game::probe::no_start_hook() {
        tracing::warn!("world probe: the hook on the script starts is left out, as asked");
        return;
    }
    match romevi_game::hooks::starts::install(image) {
        0 => tracing::info!(
            "free roam: the game's script starts are watched (only the story script and Photo Mode start once free roam begins)"
        ),
        code => tracing::warn!(
            "free roam: script starts are not refused on this build (the runtime answered {code}); a script that starts in free roam is asked to leave instead"
        ),
    }
}

/// The game's own bug a resource's `GET_CLOSEST_VEHICLE` would reach is repaired, hooks or not.
pub(super) fn repair_closest_vehicle(image: &Image) {
    match romevi_game::repair::install(image) {
        0 => tracing::info!("GET_CLOSEST_VEHICLE is repaired for vehicles without seats"),
        code => tracing::warn!(
            "GET_CLOSEST_VEHICLE could not be repaired (the runtime answered {code}): it can end the game near a vehicle without seats"
        ),
    }
}

/// The answers to the game's own questions about unlocks, which open nothing until a server's
/// `unlock_...` settings do.
pub(super) fn install_unlocks(image: &Image) {
    match romevi_game::unlocks::site::install(image, romevi_natives::unlocks::kind_bit) {
        Ok(()) => tracing::info!("unlocks: installed"),
        Err(why @ romevi_game::unlocks::site::Refused::NotThisBuild) => {
            tracing::warn!("unlocks: {why}; the unlock settings do nothing");
            parts_off::add("the server's unlocks");
        }
        Err(why) => {
            tracing::warn!("unlocks: {why}; the unlock settings work in part or not at all");
            parts_off::add("some of the server's unlocks");
        }
    }
    if romevi_game::probe::unlocks() {
        romevi_game::unlocks::asked::keep();
    }
}

/// The question before a person's weapons fall, answered for `weapon_drops`.
pub(super) fn install_weapon_drops(image: &Image) {
    match romevi_game::hooks::weapon_drops::install(image) {
        Ok(()) => tracing::info!("weapon drops: hooked"),
        Err(why) => tracing::warn!(
            "weapon drops: {why}; with weapon_drops off people may still leave weapons behind"
        ),
    }
}

/// How much fuel vehicles use, the server's to say: the game's own until one does.
pub(super) fn install_fuel(image: &Image) {
    match romevi_game::fuel::install(image) {
        0 => tracing::info!("fuel: a server can set how much vehicles use"),
        code => {
            tracing::warn!(
                "fuel: vehicles use the game's own amount on this build, whatever the server says (the runtime answered {code})"
            );
            parts_off::add("the server's fuel use");
        }
    }
}

/// The game's own phone for server resources and the phone model the server keeps, unless the
/// switch is off.
pub(super) fn install_phone(image: &'static Image) {
    romevi_game::ui::portraits::install(image);
    if !settings::switch(settings::GAME_PHONE) {
        tracing::info!(
            "phone: off ({}=0); the phone is the game's alone",
            settings::GAME_PHONE
        );
        return;
    }
    if !romevi_game::phone::install(image).apps {
        parts_off::add("servers' apps on the phone");
    }
    let pinned = romevi_game::phone_model::install(image);
    tracing::info!("phone: the player's phone model can be kept by the server: {pinned}");
}

/// The game's render targets followed, for a resource's pages on the screens of the game's props.
pub(super) fn install_model_screens(image: &'static Image) {
    crate::world::model_screens::install(image);
}

/// The hook that sees the game open its font library, before the game first opens it: one line
/// in the log, whether it went in or why text stays off.
pub(super) fn install_screen_text(image: &Image) {
    match romevi_game::ui::screen_text::install(image) {
        Ok(()) => tracing::info!("screen text: watching for the game's fonts"),
        Err(why) => tracing::warn!(
            "screen text: the game's fonts cannot be read ({why}); resources' text on the screen is off"
        ),
    }
}

/// The game hooks and the body pose hooks unless their switch says no: they pass through until a server shares poses.
/// The population is refused at the source only when its developer switch names a mode.
pub(super) fn install_hooks(image: &Image) {
    if settings::switch(settings::GAME_HOOKS) {
        crate::combat::hits::install(image);
    }
    if settings::switch(settings::BODY_POSE_HOOKS) {
        install_body_poses(image);
    }
    if let Some(mode) = settings::population_at_source() {
        install_population_at_source(image, mode);
    }
}

/// The experiment of the population refused where the game makes it, with the developer switch
/// set: what was patched told (the streets give the rule, `crate::world::streets`).
fn install_population_at_source(image: &Image, mode: settings::PopulationMode) {
    let report = romevi_game::hooks::population::install(image);
    tracing::info!(
        "population at source ({}): peds {}, vehicles {}; refused sites {:x?}",
        mode.name(),
        if report.peds {
            "patched"
        } else {
            "not patched"
        },
        if report.vehicles {
            "patched"
        } else {
            "not patched"
        },
        report.refused,
    );
}

/// The game's loading screen held for the join, and the UI hidden until it comes down; both
/// off with `ROMEVI_JOIN_HOLD=0`.
pub(super) fn install_join_hold(image: &Image) {
    if !settings::switch(settings::JOIN_HOLD) {
        tracing::info!(
            "join: the loading screen is not held ({}=0); the game takes it down itself",
            settings::JOIN_HOLD
        );
        return;
    }
    crate::platform::join::begin();
    let as_a_mod = crate::platform::host::other_runtime().is_some();
    crate::pages::notice::cover(crate::frame::switch::starting(as_a_mod));
    match romevi_game::hooks::loading::install(image) {
        0 => tracing::info!(
            "join: the game's loading screen is held until the player stands at the spawn; the UI is hidden until then"
        ),
        code => tracing::warn!(
            "join: the loading screen cannot be held on this build (the runtime answered {code}); the UI is hidden until the game takes it down"
        ),
    }
}

/// The body pose hooks placed, and what the runtime refused told.
fn install_body_poses(image: &Image) {
    let report = romevi_game::pose::install(image);
    if report.poses() {
        tracing::info!(
            "body poses: hooks placed (clips {})",
            if report.clips {
                "read and held"
            } else {
                "not hooked"
            }
        );
    } else {
        tracing::warn!(
            "body poses: the runtime refused {:?}: stand-ins animate themselves",
            report.refused
        );
    }
}

/// The game's own crash guards, then the clock's hooks (off until a session shares the clock)
/// and the Wasted screen's (off until a server hides it): one line each in the log, whether it
/// went in or why not.
pub(super) fn guard(image: &Image) {
    let guards = romevi_game::guards::install(image);
    for (name, outcome) in &guards {
        match outcome {
            romevi_game::guards::Outcome::Skipped(_) => {
                tracing::warn!("crash guard {name}: {outcome}")
            }
            _ => tracing::info!("crash guard {name}: {outcome}"),
        }
    }
    let placed = guards
        .iter()
        .filter(|(_, outcome)| !matches!(outcome, romevi_game::guards::Outcome::Skipped(_)))
        .count();
    tracing::info!("crash guards: {placed} of {} in", guards.len());
    for (name, hooked) in romevi_game::clock::install(image) {
        match hooked {
            romevi_game::clock::Hooked::In => tracing::info!("clock hook {name}: in"),
            romevi_game::clock::Hooked::FromBefore => {
                tracing::info!("clock hook {name}: in from before a reload, used again")
            }
            romevi_game::clock::Hooked::Not(why) => {
                tracing::warn!(
                    "clock hook {name}: not in ({why}); the game pauses or slows there on a server too"
                );
                parts_off::add("the world running on behind menus");
            }
        }
    }
    match romevi_game::wasted_screen::install(image) {
        Ok(true) => tracing::info!("wasted screen hook: in"),
        Ok(false) => tracing::info!("wasted screen hook: in from before a reload, used again"),
        Err(why) => {
            tracing::warn!(
                "wasted screen hook: not in ({why}); wasted_screen off hides only the red screen"
            );
            parts_off::add("the server's own death screen");
        }
    }
}

/// The natives' table parsed now, on a thread of its own, so the game's first frame only reads
/// it instead of parsing it on the frame thread. Attach returns at once: the game waits for
/// nothing; a first frame that comes before the parse is done waits only for the rest of it, as
/// it waited for all of it before. Without a thread it is parsed here, while the game still
/// waits for attach.
fn load_natives() {
    let started = std::thread::Builder::new()
        .name("romevi-natives".into())
        .spawn(romevi_natives::load);
    if let Err(error) = started {
        tracing::warn!("the natives' table is parsed at attach: no thread for it ({error})");
        romevi_natives::load();
    }
}

/// The environment the framework's parts read: the settings resolved, with the local voice
/// settings in `home`.
fn set_environment(home: Option<&Path>) {
    let voice = match home.map(settings::voice_settings) {
        Some(Ok(voice)) => voice,
        Some(Err(error)) => {
            tracing::warn!("ignoring local voice settings: {error}");
            Default::default()
        }
        None => Default::default(),
    };
    let values = settings::resolve(settings::text, &voice, dll_dir().as_deref());
    for (name, value) in &values {
        // SAFETY: the runtime attaches the framework before any game thread starts, and this DLL
        // has started none: nothing else reads or writes the environment now.
        unsafe { std::env::set_var(name, value) };
    }
}

/// Resources' pages in the pause menu, its Game entry left out on a server, then its development
/// probe (never on for players).
pub(super) fn install_pause_menu(image: &Image) {
    crate::gameui::pause::install(image);
    crate::frame::game_entry::install(image);
    crate::gameui::pause::probe::install(image);
}

/// What starts a story save answers "not now" (`romevi_game::saves`): the two natives and the
/// pause menu write none.
pub(super) fn refuse_saves(image: &Image) {
    for (native, replaced) in romevi_game::saves::install(image) {
        match replaced {
            romevi_game::saves::Replaced::In => {
                tracing::info!("saves: {native} answers \"not now\": it writes no story save")
            }
            other => tracing::warn!(
                "saves: {native} is not held on this build ({other:?}): the game may write saves"
            ),
        }
    }
}

/// The development probe's setting read and told in the log, and its counters installed.
pub(super) fn configure_probe(image: &Image) {
    let probe = romevi_game::probe::configure(settings::text(romevi_game::probe::ENV).as_deref());
    if probe.on() {
        tracing::warn!(
            "world probe on ({}): starts logged {}, saves counted {}, street events not tried yet {}, gas stations run {}, continued start {}, unlocks counted {}, assets there and back {}, scripts allowed in free roam: {}",
            romevi_game::probe::ENV,
            probe.starts,
            probe.saves,
            probe.events,
            probe.gas_stations,
            probe.forced_save,
            probe.unlocks,
            probe.assets,
            if probe.allowed.is_empty() {
                "none".to_owned()
            } else {
                probe
                    .allowed
                    .iter()
                    .map(|h| format!("{h:08X}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        );
    }
    if !probe.ignored.is_empty() {
        tracing::warn!(
            "world probe: ignored {:?} in {}",
            probe.ignored,
            romevi_game::probe::ENV
        );
    }
    if let Some(codes) = romevi_game::probe::install(image) {
        for (native, code) in codes {
            match code {
                0 => tracing::info!("world probe: {native} requests are counted"),
                code => tracing::warn!(
                    "world probe: {native} cannot be counted on this build (the runtime answered {code})"
                ),
            }
        }
    }
}

/// The folder this DLL was loaded from.
fn dll_dir() -> Option<PathBuf> {
    settings::client_dll().and_then(|p| p.parent().map(PathBuf::from))
}

/// Read the drawing layer's switch once, and say so when it is off.
fn settle_drawing_layer() {
    if !settings::settle_drawing_layer() {
        tracing::warn!(
            "safe start ({}=0): the drawing layer is off; nothing is drawn over the game and the pages' host is not started",
            settings::DRAWING_LAYER
        );
    }
}
