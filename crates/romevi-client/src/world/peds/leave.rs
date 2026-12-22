// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Leaving the server for another (a switch): every copy is deleted.

use crate::game::Game;

use super::copies::{PEDS, publish};

/// Forget the server's orders, delete every copy, and say so in the registry.
pub(crate) fn leave(game: &Game) {
    super::orders::clear();
    let Ok(mut peds) = PEDS.lock() else {
        return;
    };
    super::tick::drop_copies(game, &mut peds);
    publish(&peds);
}

/// Whether a copy of a server's entity is still here.
pub(crate) fn holds() -> bool {
    PEDS.lock().is_ok_and(|peds| !peds.copies.is_empty())
}
