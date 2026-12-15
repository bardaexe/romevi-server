// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What exists in this game, as the server's owner set it (`romevi:features`,
//! [`romevi_session::features`]): the map, the places, the game's activities and street events.
//!
//! - **The map.** `map_revealed` takes the fog off the radar and the pause map
//!   (`SET_MINIMAP_HIDE_FOW`), set once free roam has begun and again every few seconds while it
//!   is on, since the game's own scripts set it too; turned off, the fog is given back once.
//!   Marking every location discovered waits for the location registry's natives to be proven.
//! - **The idle entry.** With `map_idle_entry` off the game's "Explore Leonida" entry is never
//!   built ([`romevi_game::map`]): one byte of the story's map library, changed once the library
//!   is loaded, only when its bytes are exactly the game's, and put back when the setting is
//!   turned on. Checked every second, so a library the game loads again is changed again.
//! - **The places, activities and street events** are logged as they arrive; each place type
//!   takes effect when it is released.
//!
//! An older server sends no features: then nothing here changes the game.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::map::{Applied, Patch};
use romevi_session::features::Features;
use serde_json::json;

use crate::natives::Game;

/// How often the idle entry's byte is checked, and the fog set again while revealed.
const CHECK_EVERY: Duration = Duration::from_secs(1);
const FOG_EVERY: Duration = Duration::from_secs(5);

/// What this game last did.
struct Done {
    /// The fog as last set: `Some(hidden)`.
    fog: Option<bool>,
    fog_at: Option<Instant>,
    checked_at: Option<Instant>,
    /// What the last idle-entry check found, to log only changes.
    entry: Option<Applied>,
}

static DONE: Mutex<Done> = Mutex::new(Done {
    fog: None,
    fog_at: None,
    checked_at: None,
    entry: None,
});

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

/// One line for the log: every switch the server sent.
fn describe(features: &Features) -> String {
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
    format!(
        "the server's features: map_revealed {}, map_idle_entry {}, activities {}, world_events {}; places on: {}; places off: {}",
        on_off(features.map_revealed),
        on_off(features.map_idle_entry),
        on_off(features.activities),
        on_off(features.world_events),
        list(true),
        list(false),
    )
}

/// The idle entry's state the server wants.
fn wanted_entry(features: &Features) -> Patch {
    if features.map_idle_entry {
        Patch::Game
    } else {
        Patch::Removed
    }
}

/// Whether the fog is set this frame, and to what: on a change, and again every
/// [`FOG_EVERY`] while the map is revealed.
fn fog_due(done: &Done, revealed: bool, now: Instant) -> Option<bool> {
    match done.fog {
        Some(hidden) if hidden != revealed => Some(revealed),
        None if revealed => Some(true),
        // Not revealed and never touched: the game's own fog, left alone.
        None => None,
        Some(true) => done
            .fog_at
            .is_none_or(|at| now.saturating_duration_since(at) >= FOG_EVERY)
            .then_some(true),
        Some(false) => None,
    }
}

/// One line for a check of the idle entry, when it differs from the last.
fn entry_line(applied: Applied) -> String {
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
/// the server's world.
pub(crate) fn tick(game: &Game, free_roam: bool) {
    let Some(features) = romevi_session::features::current() else {
        return;
    };
    let Ok(mut done) = DONE.lock() else {
        return;
    };
    let now = Instant::now();
    if done
        .checked_at
        .is_none_or(|at| now.saturating_duration_since(at) >= CHECK_EVERY)
    {
        done.checked_at = Some(now);
        // SAFETY: from the features' tick, on the game's main thread, where its scripts run.
        let applied = unsafe { romevi_game::map::apply(game.image(), wanted_entry(&features)) };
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
    if !free_roam {
        return;
    }
    if let Some(hidden) = fog_due(&done, features.map_revealed, now) {
        if game.run("SET_MINIMAP_HIDE_FOW", &[json!(hidden)]) {
            if done.fog != Some(hidden) {
                tracing::info!(
                    "map: fog {} (map_revealed {})",
                    if hidden { "hidden" } else { "given back" },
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
/// does (a reconnect to the same server sends the same).
pub(crate) fn clear() {
    if let Ok(mut done) = DONE.lock() {
        done.checked_at = None;
        done.entry = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn features(revealed: bool, idle: bool) -> Features {
        Features::parse(&json!({
            "schema": 1, "revision": 1, "mapRevealed": revealed, "mapIdleEntry": idle,
            "places": {"gun_shops": true, "real_estate": false, "banks": true}
        }))
        .unwrap()
    }

    fn done(fog: Option<bool>, fog_at: Option<Instant>) -> Done {
        Done {
            fog,
            fog_at,
            checked_at: None,
            entry: None,
        }
    }

    #[test]
    fn the_fog_is_set_on_a_change_and_kept_while_revealed() {
        let now = Instant::now();
        // Never touched: revealed hides it; not revealed leaves the game's own.
        assert_eq!(fog_due(&done(None, None), true, now), Some(true));
        assert_eq!(fog_due(&done(None, None), false, now), None);
        // Hidden: set again only every few seconds.
        let hidden = done(Some(true), Some(now));
        assert_eq!(fog_due(&hidden, true, now + Duration::from_secs(1)), None);
        assert_eq!(fog_due(&hidden, true, now + FOG_EVERY), Some(true));
        // Turned off: given back once, then left alone.
        assert_eq!(fog_due(&hidden, false, now), Some(false));
        let back = done(Some(false), Some(now));
        assert_eq!(fog_due(&back, false, now + FOG_EVERY * 10), None);
        // Turned on again.
        assert_eq!(fog_due(&back, true, now), Some(true));
    }

    #[test]
    fn the_idle_entry_follows_the_setting() {
        assert_eq!(wanted_entry(&features(true, false)), Patch::Removed);
        assert_eq!(wanted_entry(&features(true, true)), Patch::Game);
    }

    #[test]
    fn the_log_line_names_every_switch() {
        let line = describe(&features(true, false));
        assert!(line.contains("map_revealed on"), "{line}");
        assert!(line.contains("map_idle_entry off"), "{line}");
        assert!(line.contains("places on: banks, gun_shops"), "{line}");
        assert!(line.contains("places off: real_estate"), "{line}");
        assert!(line.contains("activities off") && line.contains("world_events off"));
        let lines = [
            entry_line(Applied::Changed(Patch::Removed)),
            entry_line(Applied::Already(Patch::Game)),
            entry_line(Applied::Missing(romevi_game::map::Missing::NotLoaded)),
            entry_line(Applied::Unexpected([0xAB; romevi_game::map::WINDOW])),
            entry_line(Applied::ReadOnly),
        ];
        assert!(lines[0].contains("removed"));
        assert!(lines[1].contains("game's own"));
        assert!(lines[2].contains("waits"));
        assert!(lines[3].contains("NOT changed") && lines[3].contains("ABAB"));
        assert!(lines[4].contains("NOT changed"));
    }
}
