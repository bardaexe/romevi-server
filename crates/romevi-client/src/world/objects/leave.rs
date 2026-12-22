// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Leaving the server for another (a switch): every copy is deleted.

use crate::game::Game;

use super::copies::{OBJECTS, publish};

/// Forget the server's orders, delete every copy, and say so in the registry.
pub(crate) fn leave(game: &Game) {
    super::orders::clear();
    let Ok(mut objects) = OBJECTS.lock() else {
        return;
    };
    super::tick::drop_copies(game, &mut objects);
    publish(&objects);
}

/// Whether a copy of a server's entity is still here.
pub(crate) fn holds() -> bool {
    OBJECTS
        .lock()
        .is_ok_and(|objects| !objects.copies.is_empty())
}
