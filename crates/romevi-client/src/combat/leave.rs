// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Leaving the server for another (a switch): the hooks' policy forgets the server's stand-ins,
//! copies and peds, the events not taken are dropped, the fires are put out, and the server's
//! damage orders are forgotten. The hooks themselves stay installed for the game run.

use std::collections::BTreeMap;

use crate::game::Game;

/// Empty the policy's lists, drop the hooks' events, put out the fires, forget the orders.
pub(crate) fn leave(game: &Game) {
    if let Ok(mut known) = super::hits::STAND_INS.lock() {
        known.clear();
    }
    super::hits::set_policy(&BTreeMap::new(), &BTreeMap::new(), Vec::new());
    drop(romevi_game::hooks::drain());
    super::blasts::leave(game);
    super::fight::clear();
    super::aim::clear();
}

/// Whether the fight keeps a server's stand-ins, or a blast of the server's.
pub(crate) fn holds() -> bool {
    super::hits::STAND_INS
        .lock()
        .is_ok_and(|known| !known.is_empty())
        || super::blasts::holds()
}
