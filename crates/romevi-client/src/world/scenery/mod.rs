// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own scenery objects that resources hide (`Order::SceneryHide`): kept, and hidden
//! in this game while the player is near them, a few a frame.
//!
//! An object is named the way the game places it: its model's key and its place. It is hidden
//! two ways at once:
//! - a model hide (`CREATE_MODEL_HIDE_EXCLUDING_SCRIPT_OBJECTS`) of that model in a small sphere
//!   at its place, which takes the map's own placed objects and never one a script made. The
//!   game applies such a hide only to what is loaded when it is made, so while the player is
//!   within `kept::HIDE_RANGE` it is taken back (`REMOVE_MODEL_HIDE`) and made again
//!   every `kept::REFRESH`, in the same frame; farther away it is taken back;
//! - the loose object of that model found there, if any, that no script made and nothing holds:
//!   it is frozen, made not solid and not visible, and given back as it was (frozen, solid)
//!   when the hide goes, if it is still that object.
//!
//! A hide given back goes at once. The session ending gives every hide back.
//!
//! Not checked in the game: that a model hide takes a single object at its origin with this
//! sphere, and which stock objects need the loose-object way.

use std::sync::Mutex;
use std::time::Instant;

use romevi_session::Order;

use crate::game::Game;

mod game;
mod kept;
#[cfg(test)]
mod tests;

use game::{InGame, Original};
use kept::Kept;

/// The hides as this game keeps them.
static KEPT: Mutex<Kept<Original>> = Mutex::new(Kept::new());

fn kept() -> std::sync::MutexGuard<'static, Kept<Original>> {
    KEPT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// From the session thread: the server's scenery orders of one turn.
pub(crate) fn orders(received: &[Order]) {
    let mut kept = kept();
    for order in received {
        if let Order::SceneryHide(hide) = order {
            kept.order(hide.model, hide.at, hide.hidden);
        }
    }
}

/// The session ended: every hide goes.
pub(crate) fn clear() {
    kept().give_back_all();
}

/// Whether a hide of a server is still kept (a given back one until it is gone).
pub(crate) fn holds() -> bool {
    !kept().hides.is_empty()
}

/// Once a frame: a few kept hides put right, for the local player at `me`.
pub(crate) fn tick(game: &Game, me: Option<[f32; 3]>) {
    kept().step(&InGame(game), me, Instant::now());
}
