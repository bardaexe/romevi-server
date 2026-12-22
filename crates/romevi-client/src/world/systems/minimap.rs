// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `minimap_auto_hide` on (the default) leaves the minimap to the player's own setting in the
//! game. Off, for a server that wants it so, keeps the minimap on when the player stands still: the
//! game is told `_SET_SHOW_MINIMAP_OVERRIDE(true)` on the change and again every
//! [`MINIMAP_EVERY`], since its own scripts may clear it. On again, it is told `false` once. A
//! player whose own minimap setting is off ([`romevi_game::screens::MINIMAP_OFF`]) is left as
//! they chose. Whether the override keeps the minimap on needs checking in the game.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::screens::{MINIMAP_OFF, minimap_setting};
use romevi_session::features::Features;
use serde_json::json;

use crate::game::{Game, native};

/// The system's name.
pub(super) const SYSTEM: &str = "minimap_auto_hide";
/// How often the override is told again.
pub(super) const MINIMAP_EVERY: Duration = Duration::from_secs(1);

/// What this game last told: the override on or off, and when.
pub(super) type Told = Option<(bool, Instant)>;

/// The override to tell now, if any: kept on (`keep`) is told again every [`MINIMAP_EVERY`];
/// let go, `false` once after this game told `true`.
pub(super) fn due(told: Told, keep: bool, now: Instant) -> Option<bool> {
    match told {
        None => keep.then_some(true),
        Some((was, _)) if was != keep => Some(keep),
        Some((true, at)) if now.saturating_duration_since(at) >= MINIMAP_EVERY => Some(true),
        Some(_) => None,
    }
}

static TOLD: Mutex<Told> = Mutex::new(None);

/// Once a frame in free roam.
pub(super) fn tick(game: &Game, features: &Features, now: Instant) {
    let Ok(mut told) = TOLD.lock() else {
        return;
    };
    let chosen_off = minimap_setting(game.image()) == Some(MINIMAP_OFF);
    let keep = !features.system(SYSTEM) && !chosen_off;
    let Some(on) = due(*told, keep, now) else {
        return;
    };
    if told.is_none_or(|(was, _)| was != on) {
        let state = if on { "kept on" } else { "the player's again" };
        tracing::info!("systems: minimap {state}");
    }
    game.run(native!("_SET_SHOW_MINIMAP_OVERRIDE"), &[json!(on)]);
    *told = Some((on, now));
}

/// Leaving the server for another: the minimap is the player's again.
pub(super) fn leave(game: &Game) {
    let Ok(mut told) = TOLD.lock() else {
        return;
    };
    if matches!(*told, Some((true, _))) {
        game.run(native!("_SET_SHOW_MINIMAP_OVERRIDE"), &[json!(false)]);
    }
    *told = None;
}

/// Whether the minimap is kept on for a server.
pub(super) fn holds() -> bool {
    TOLD.lock()
        .is_ok_and(|told| matches!(*told, Some((true, _))))
}
