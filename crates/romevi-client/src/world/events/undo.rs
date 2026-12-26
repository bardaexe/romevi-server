// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The street events put back for a switch to another server.

use crate::game::Game;

use super::orders::{STATE, clear};
use super::share;
use super::tick::tick;

/// The old server's word forgotten and the hosted event told to leave: free roam ends its script,
/// as when a session ends, and nothing starts before the next server says so.
pub(crate) fn leave(game: &Game) {
    clear();
    tick(game, false);
    share::forget();
}

/// Whether the old server's word, or an event hosted for it that was not told to leave, is still
/// here.
pub(crate) fn holds() -> bool {
    let told = STATE.lock().is_ok_and(|state| {
        state.word.is_some()
            || !state.orders.is_empty()
            || !state.answers.is_empty()
            || state.hosting.event().is_some()
    });
    told || share::kept()
}
