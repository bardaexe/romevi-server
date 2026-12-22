// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Leaving the server for another (a switch): every copy is deleted, and so are the cars the
//! player brought in (a reconnect keeps those: the same server takes them again).

use crate::game::Game;

use super::copies::{VEHICLES, publish};

/// Forget the server's orders, delete every copy and every car kept, and say so in the
/// registry.
pub(crate) fn leave(game: &Game) {
    super::orders::clear();
    super::look::clear();
    let Ok(mut vehicles) = VEHICLES.lock() else {
        return;
    };
    super::tick::drop_copies(game, &mut vehicles);
    vehicles.conditions.leave();
    for guid in std::mem::take(&mut vehicles.kept) {
        game.delete(guid);
    }
    publish(&vehicles);
}

/// Whether a copy, a kept car or a car's broken parts of a server are still here.
pub(crate) fn holds() -> bool {
    VEHICLES.lock().is_ok_and(|vehicles| {
        !vehicles.copies.is_empty() || !vehicles.kept.is_empty() || vehicles.conditions.holds()
    })
}
