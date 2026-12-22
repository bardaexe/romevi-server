// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `wasted_screen` off, or the whole `death_system` off: no Wasted text and no red screen while the player is dead, for a server
//! with its own downed and respawn screens. While the player is dead the game's HUD phase is
//! skipped ([`romevi_game::wasted_screen`]) and its screen effects are stopped every frame; the
//! frame they live again, or the switch is on again, or free roam ends, the HUD is drawn as the
//! game draws it. The death sound and the camera are left alone. Without the hook (another build
//! of the game) only the red screen goes, and the log says so once.

use std::sync::atomic::{AtomicBool, Ordering};

use romevi_session::features::Features;
use serde_json::json;

use crate::game::{Game, native};

/// The game system's name.
pub(super) const SYSTEM: &str = "wasted_screen";

/// The missing hook was logged.
static SAID: AtomicBool = AtomicBool::new(false);

/// Whether the screen is hidden now: the switch is off and the player is dead. Alive, or on:
/// the game's own.
pub(super) fn hides(features: &Features, dead: bool) -> bool {
    dead && !super::effects::shows(features, SYSTEM)
}

/// Once a frame in free roam.
pub(super) fn tick(game: &Game, features: &Features) {
    if super::effects::shows(features, SYSTEM) {
        romevi_game::wasted_screen::hide(false);
        return;
    }
    let ped = game.entity(native!("PLAYER_PED_ID"), &[]);
    let dead =
        ped.is_some_and(|ped| game.bool(native!("IS_PED_DEAD_OR_DYING"), &[ped, json!(true)]));
    let hidden = hides(features, dead);
    romevi_game::wasted_screen::hide(hidden);
    if !hidden {
        return;
    }
    game.run(native!("ANIMPOSTFX_STOP_ALL"), &[]);
    if !romevi_game::wasted_screen::active() && !SAID.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            "systems: wasted_screen off, but the HUD phase's hook is not in: only the red screen \
             is taken away"
        );
    }
}

/// Free roam ended or the session did: the HUD as the game draws it.
pub(super) fn release() {
    romevi_game::wasted_screen::hide(false);
}
