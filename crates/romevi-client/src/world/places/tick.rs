// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The features' frame: the idle entry checked, the radar's flag and the fog pass; what the
//! server sent logged; the session ended.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::map::{Applied, Patch};
use romevi_session::features::Features;
use serde_json::json;

use crate::game::{Game, native};

use super::fog::{Reveal, fog_due, fog_of_war};
use super::holds::HOLDS;

/// How often the idle entry's byte is checked, and the radar's flag set again while revealed.
pub(super) const CHECK_EVERY: Duration = Duration::from_secs(1);

/// What this game last did.
pub(super) struct Done {
    /// The radar's flag as last set: `Some(hidden)`.
    pub(super) fog: Option<bool>,
    pub(super) fog_at: Option<Instant>,
    pub(super) checked_at: Option<Instant>,
    /// What the last idle-entry check found, to log only changes.
    pub(super) entry: Option<Applied>,
    /// The fog pass.
    pub(super) reveal: Reveal,
    /// A fog pass started since the fog was last reset: turning the setting off resets it.
    pub(super) opened: bool,
    /// Fog passes started in this game.
    pub(super) passes: u32,
}

pub(super) static DONE: Mutex<Done> = Mutex::new(Done {
    fog: None,
    fog_at: None,
    checked_at: None,
    entry: None,
    reveal: Reveal::Due,
    opened: false,
    passes: 0,
});

/// What exists in this game (the map, the places), from `events`: kept for the main thread
/// (this module).
pub(crate) fn features(received: &[romevi_session::Order]) {
    let before = crate::platform::features::current();
    if let Err(error) = crate::platform::features::receive(received) {
        tracing::warn!("the server's features were not understood: {error}");
    }
    let after = crate::platform::features::current();
    self::received(before.as_ref(), after.as_ref());
}

/// From the session thread, after a synchronisation: say what changed.
pub(crate) fn received(before: Option<&Features>, now: Option<&Features>) {
    let Some(now) = now else {
        return;
    };
    if before.is_some_and(|before| before.same_settings(now)) {
        return;
    }
    tracing::info!("{}", describe(now));
}

/// One line for the log: every switch the server sent, and the game systems that are off.
pub(super) fn describe(features: &Features) -> String {
    let on_off = |on: bool| if on { "on" } else { "off" };
    let list = |on: bool| {
        let names: Vec<&str> = features
            .places
            .iter()
            .filter(|(_, value)| **value == on)
            .map(|(name, _)| name.as_str())
            .collect();
        if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        }
    };
    let systems_off: Vec<&str> = romevi_session::features::SYSTEMS
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !features.system(name))
        .collect();
    format!(
        "the server's features: map_revealed {}, map_idle_entry {}, activities {}, world_events {}; places on: {}; places off: {}; systems off: {}",
        on_off(features.map_revealed),
        on_off(features.map_idle_entry),
        on_off(features.activities),
        on_off(features.world_events),
        list(true),
        list(false),
        if systems_off.is_empty() {
            "none".to_owned()
        } else {
            systems_off.join(", ")
        },
    )
}

/// The idle entry's state the server wants.
pub(super) fn wanted_entry(features: &Features) -> Patch {
    if features.map_idle_entry {
        Patch::Game
    } else {
        Patch::Removed
    }
}

/// One line for a check of the idle entry, when it differs from the last.
pub(super) fn entry_line(applied: Applied) -> String {
    match applied {
        Applied::Already(Patch::Removed) | Applied::Changed(Patch::Removed) => {
            "map: the game's \"Explore Leonida\" entry is removed (map_idle_entry off)".to_owned()
        }
        Applied::Already(_) | Applied::Changed(_) => {
            "map: the game's \"Explore Leonida\" entry is the game's own (map_idle_entry on)"
                .to_owned()
        }
        Applied::Missing(missing) => {
            format!("map: the idle entry waits: {missing}")
        }
        Applied::Unexpected(bytes) => format!(
            "map: the idle entry is NOT changed: the map library's bytes are not the expected ones ({})",
            bytes.iter().map(|b| format!("{b:02X}")).collect::<String>()
        ),
        Applied::ReadOnly => {
            "map: the idle entry is NOT changed: the map library's code cannot be written"
                .to_owned()
        }
    }
}

/// Once a frame, from the features' tick. `free_roam`: the story is ended and the player is in
/// the server's world. Inside the framework's own scope: its own holds are set here.
pub(crate) fn tick(game: &Game, free_roam: bool) {
    let Some(features) = crate::platform::features::current() else {
        return;
    };
    let Ok(mut done) = DONE.lock() else {
        return;
    };
    let now = Instant::now();
    check_entry(game, &mut done, &features, now);
    if !free_roam {
        return;
    }
    radar_flag(game, &mut done, features.map_revealed, now);
    fog_of_war(game, &mut done, features.map_revealed);
    drop(done);
    super::own::tick(game, &features);
}

/// The idle entry's byte, every [`CHECK_EVERY`]: changed or put back as the server wants it,
/// and logged when what it found changes.
fn check_entry(game: &Game, done: &mut Done, features: &Features, now: Instant) {
    if done
        .checked_at
        .is_none_or(|at| now.saturating_duration_since(at) >= CHECK_EVERY)
    {
        done.checked_at = Some(now);
        // SAFETY: from the features' tick, on the game's main thread, where its scripts run.
        let applied = unsafe { romevi_game::map::apply(game.image(), wanted_entry(features)) };
        let seen = match applied {
            // Changed or already so: the same news.
            Applied::Changed(patch) => Applied::Already(patch),
            other => other,
        };
        if done.entry != Some(seen) {
            let line = entry_line(applied);
            match applied {
                Applied::Unexpected(_) | Applied::ReadOnly => tracing::warn!("{line}"),
                _ => tracing::info!("{line}"),
            }
            done.entry = Some(seen);
        }
    }
}

/// The radar's own fog flag, set when due ([`fog_due`]) and logged when it changes.
fn radar_flag(game: &Game, done: &mut Done, revealed: bool, now: Instant) {
    if let Some(hidden) = fog_due(done, revealed, now) {
        if game.run(native!("SET_MINIMAP_HIDE_FOW"), &[json!(hidden)]) {
            if done.fog != Some(hidden) {
                tracing::info!(
                    "map: radar fog flag {} (map_revealed {})",
                    if hidden { "set" } else { "given back" },
                    if hidden { "on" } else { "off" }
                );
            }
            done.fog = Some(hidden);
        } else if done.fog != Some(hidden) {
            tracing::warn!("map: SET_MINIMAP_HIDE_FOW was not run; tried again");
        }
        done.fog_at = Some(now);
    }
}

/// The session ended: the next server says again what it wants. What was done stays until it
/// does (a reconnect to the same server sends the same); the fog pass runs again in the next
/// session, and the holds are logged again.
pub(crate) fn clear() {
    if let Ok(mut done) = DONE.lock() {
        done.checked_at = None;
        done.entry = None;
        done.reveal = Reveal::Due;
    }
    if let Ok(mut holds) = HOLDS.lock() {
        holds.checked_at = None;
        holds.seen = None;
        holds.left = None;
        holds.unreadable = false;
        holds.stopped = false;
        // The framework's own holds stay as the game keeps them; the next read says again
        // which are listed.
        holds.framework = None;
        holds.own_stopped = false;
    }
}
