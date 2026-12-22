// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Leaving the server for another (a switch): what the server's map switches did is put back
//! as the game had it. The radar's fog flag and the idle entry are given back, an uncovered map
//! is fogged again, and the framework's own holds are released. The story's holds the framework
//! released stay released: the story never runs on a server, and the next server says again
//! which places it keeps.

use romevi_game::map::{Applied, Patch};
use serde_json::json;

use super::fog::reset_fog;
use super::holds::HOLDS;
use super::tick::DONE;
use crate::game::{Game, native};

/// Give back the fog flag, the idle entry and the fog, and release the framework's own holds.
pub(crate) fn leave(game: &Game) {
    if let Ok(mut done) = DONE.lock() {
        if done.fog == Some(true) && game.run(native!("SET_MINIMAP_HIDE_FOW"), &[json!(false)]) {
            done.fog = Some(false);
        }
        // SAFETY: the switch's world stage runs on the game's main thread, inside the
        // framework's script scope (`frame/schedule.rs`).
        let applied = unsafe { romevi_game::map::apply(game.image(), Patch::Game) };
        if matches!(applied, Applied::Already(_) | Applied::Changed(_)) {
            done.entry = Some(Applied::Already(Patch::Game));
        }
        if done.opened {
            reset_fog(game, &mut done);
        }
    }
    let Ok(mut holds) = HOLDS.lock() else {
        return;
    };
    let own: Vec<u32> = holds.own.keys().copied().collect();
    for hash in own {
        if game.run(
            native!("_SET_HELD_LOCATION_CATEGORY"),
            &[json!(hash), json!(false)],
        ) {
            holds.own.remove(&hash);
        }
    }
}

/// Whether a server's map switch is still on: the radar's fog flag set, the idle entry removed,
/// the map uncovered, or one of the framework's own holds kept.
pub(crate) fn held() -> bool {
    let done = DONE.lock().is_ok_and(|done| {
        done.fog == Some(true)
            || done.opened
            || matches!(
                done.entry,
                Some(Applied::Already(Patch::Removed) | Applied::Changed(Patch::Removed))
            )
    });
    done || HOLDS.lock().is_ok_and(|holds| !holds.own.is_empty())
}
