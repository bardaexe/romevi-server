// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Leaving the server for another (a switch): the streets are this game's own again. The
//! entities the server's streets made are copies, deleted with the vehicles and peds; the game's
//! own population it deleted is the game's to make again.

use super::state::STATE;

/// Everything kept of the server's streets goes, its orders not taken yet too.
pub(crate) fn leave() {
    if let Ok(mut streets) = STATE.lock() {
        streets.reset = true;
        super::tick::reset(&mut streets);
    }
}

/// Whether anything of a server's streets is kept: cells given, places kept clear, proposals or
/// deletions under way, orders not taken.
pub(crate) fn holds() -> bool {
    STATE.lock().is_ok_and(|streets| {
        streets.on
            || !streets.cells.is_empty()
            || !streets.clear.is_empty()
            || !streets.orders.is_empty()
            || !streets.proposed.is_empty()
            || !streets.deleting.is_empty()
            || !streets.accepted.is_empty()
    })
}
