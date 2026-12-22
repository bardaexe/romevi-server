// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Leaving the server for another (a switch): every stand-in goes (its ped and its private
//! car), and what resources said of the other players is forgotten.

use crate::game::Game;

use super::stand_in::{STAND_INS, publish, remove};

/// Remove every stand-in and forget the looks and the passing through.
pub(crate) fn leave(game: &Game) {
    super::clear();
    super::sit::clear();
    super::carry::tick(game, false, None);
    super::fastened::leave(game);
    let Ok(mut stand_ins) = STAND_INS.lock() else {
        return;
    };
    for (_, stand_in) in std::mem::take(&mut stand_ins.list) {
        remove(game, stand_in);
    }
    stand_ins.made.clear();
    publish(&stand_ins);
}

/// Whether a stand-in, a look, a carry or an attachment of a player is still here.
pub(crate) fn holds() -> bool {
    STAND_INS
        .lock()
        .is_ok_and(|stand_ins| !stand_ins.list.is_empty())
        || !super::look::looks().is_empty()
        || super::carry::shows()
        || super::fastened::holds()
}
