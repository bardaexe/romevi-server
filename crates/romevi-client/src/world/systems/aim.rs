// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's lock-on mode as the server says it: without a lock while `aim_assist` is off for this
//! player, or the preset's. The game keeps a forced mode apart from the player's setting, so it
//! outlives a death or another character and nothing is saved. It is told on a change and again every
//! [`LAW_EVERY`], since the game's own scripts may take it back; told that none is forced, the
//! player's own counts again. A game no server gave a mode is never told.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use romevi_session::features::Features;
use romevi_session::features::aim::{AimHelp, FREE_AIM_MODE};
use serde_json::json;

use super::law::LAW_EVERY;
use crate::game::{Game, native};

/// The game's word for no forced mode.
const NONE_FORCED: i64 = -1;

/// The mode this game was last told to force, and when.
pub(super) type Told = Option<(u8, Instant)>;

static TOLD: Mutex<Told> = Mutex::new(None);
/// The game did not take the mode when it was last told.
static REFUSED: AtomicBool = AtomicBool::new(false);

/// The mode the server forces, if it does.
pub(super) fn wanted(features: Option<&Features>) -> Option<u8> {
    match features?.aim_help() {
        AimHelp::Off => Some(FREE_AIM_MODE),
        AimHelp::Preset { mode, .. } => Some(mode),
        AimHelp::Untouched | AimHelp::Player { .. } => None,
    }
}

/// Whether the game is to be told `wanted` now, after `told`.
pub(super) fn due(told: Told, wanted: Option<u8>, now: Instant) -> bool {
    match (told, wanted) {
        (None, None) => false,
        (Some((was, at)), Some(mode)) => {
            was != mode || now.saturating_duration_since(at) >= LAW_EVERY
        }
        _ => true,
    }
}

/// Once a frame; `features` are the server's while this game is in its world.
pub(super) fn tick(game: &Game, features: Option<&Features>, now: Instant) {
    let wanted = wanted(features);
    let Ok(mut told) = TOLD.lock() else {
        return;
    };
    if !due(*told, wanted, now) {
        return;
    }
    let mode = wanted.map_or(NONE_FORCED, i64::from);
    // The second argument would keep the player's own mode where it has less help.
    let taken = game.run(
        native!("SET_PLAYER_TARGETING_MODE"),
        &[json!(mode), json!(false)],
    );
    let refused = wanted.is_some() && !taken;
    if refused && !REFUSED.load(Ordering::Relaxed) {
        tracing::warn!(
            "aim assist: the game did not take the server's lock-on mode; the player's own counts"
        );
    }
    REFUSED.store(refused, Ordering::Relaxed);
    *told = wanted.map(|mode| (mode, now));
}

/// Whether the game last refused the server's mode, so that the player's own counts.
pub(crate) fn refused() -> bool {
    REFUSED.load(Ordering::Relaxed)
}

/// Whether a mode is forced for a server.
pub(super) fn holds() -> bool {
    TOLD.lock().is_ok_and(|told| told.is_some())
}
