// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a person who goes down leaves behind, two systems, both on by default:
//!
//! - `body_loot` off: nobody can search them. At each census of the game's peds
//!   (`crate::game::census`, four a second), everyone dead or knocked out whom the game would
//!   still let be searched is marked fully looted (`_SET_ENTITY_FULLY_LOOTED`), the game's own
//!   mark for a body that has nothing left: it offers no search of one. The mark is taken off
//!   when they are up again, so a player who respawns can be robbed as before, and when the
//!   system is on again.
//! - `weapon_drops` off: their weapons do not fall ([`romevi_game::hooks::weapon_drops`]).
//!
//! Each game does this for every ped it has, whoever simulates it: the street's, a resource's,
//! the story's, the player and the other players' stand-ins. A ped handed to another game is
//! that game's to mark, and it marks its own copy already.

use std::collections::BTreeSet;
use std::sync::Mutex;

use romevi_game::hooks::weapon_drops;
use romevi_game::pools::{self, Census};
use romevi_session::features::Features;
use serde_json::{Value, json};

use crate::game::{Game, native};

/// The systems' names.
pub(super) const BODY_LOOT: &str = "body_loot";
pub(super) const WEAPON_DROPS: &str = "weapon_drops";

/// The peds marked here and not given back, by pool handle (a slot and its generation). Kept
/// from one session to the next: the next server's `on` gives them back.
static MARKED: Mutex<BTreeSet<u32>> = Mutex::new(BTreeSet::new());

/// What to do with one ped's mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    Put,
    TakeOff,
    Leave,
}

/// The mark of a ped: `off` the system, `down` dead or knocked out, `looted` the game's own
/// answer, `ours` marked here.
pub(super) fn mark(off: bool, down: bool, looted: bool, ours: bool) -> Mark {
    if off && down {
        if looted { Mark::Leave } else { Mark::Put }
    } else if ours {
        Mark::TakeOff
    } else {
        Mark::Leave
    }
}

/// Once a frame in free roam: whether weapons fall.
pub(super) fn tick(features: &Features) {
    weapon_drops::keep(!features.system(WEAPON_DROPS));
}

/// Out of the server's world: weapons fall as the game has it.
pub(super) fn release() {
    weapon_drops::keep(false);
}

/// Dead, dying or knocked out.
fn is_down(game: &Game, ped: &Value) -> bool {
    game.bool(native!("IS_PED_DEAD_OR_DYING"), &[ped.clone(), json!(true)])
        || game.bool(native!("IS_PED_INCAPACITATED"), std::slice::from_ref(ped))
}

/// Once a census of the game's peds: the marks as `body_loot` (`on`) wants them.
pub(super) fn census(game: &Game, on: bool, peds: &Census) {
    let Ok(mut marked) = MARKED.lock() else {
        return;
    };
    if on && marked.is_empty() {
        return;
    }
    let mut present = BTreeSet::new();
    for found in &peds.found {
        present.insert(found.handle);
        let ours = marked.contains(&found.handle);
        // SAFETY: from the frame's census step, inside the framework's script scope on the
        // game's main thread; `found` is live (this census found it).
        let value =
            unsafe { romevi_game::hooks::entity_value(game.image(), found.address, pools::PED) };
        let Some(ped) = value.map(crate::game::entity) else {
            continue;
        };
        let down = is_down(game, &ped);
        let looted = down
            && game.bool(
                native!("_IS_ENTITY_FULLY_LOOTED"),
                std::slice::from_ref(&ped),
            );
        let put = match mark(!on, down, looted, ours) {
            Mark::Leave => continue,
            Mark::Put => true,
            Mark::TakeOff => false,
        };
        if put {
            marked.insert(found.handle);
        } else {
            marked.remove(&found.handle);
        }
        game.run(native!("_SET_ENTITY_FULLY_LOOTED"), &[ped, json!(put)]);
    }
    marked.retain(|handle| present.contains(handle));
}

/// Once a frame while the game leaves a server for another: the marks put here taken off, from a
/// census of its own.
pub(super) fn give_back(game: &Game) {
    if !holds() {
        return;
    }
    // A pool that cannot be read now is read again the next frame.
    if let Ok(peds) = crate::game::census::take(game.image()).peds {
        census(game, true, &peds);
    }
}

/// Whether a ped is still marked for a server.
pub(super) fn holds() -> bool {
    MARKED.lock().is_ok_and(|marked| !marked.is_empty())
}
