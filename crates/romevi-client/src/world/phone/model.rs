// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The phone this game's player takes out: the one the server keeps for them (the order
//! `phoneModels`, their own entry), pinned in the game ([`romevi_game::phone_model`]); none
//! lets the game pick again. Other players' entries are their stand-ins' (`world::others`).
//!
//! While a phone is pinned the game is asked once a frame which phone the player's ped has
//! (`_GET_MOBILE_PHONE_MODEL_FOR_PED`), so the pin follows the player's ped when it changes.

use std::collections::BTreeMap;
use std::sync::Mutex;

use romevi_session::{Order, PlayerId};
use serde_json::Value;

use crate::game::{Game, native};

/// The server's phone models by player, as the orders told them.
static TOLD: Mutex<BTreeMap<u64, u64>> = Mutex::new(BTreeMap::new());

fn told() -> std::sync::MutexGuard<'static, BTreeMap<u64, u64>> {
    TOLD.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `received`'s phone models into `table` ([`romevi_session::order::PhoneModels::apply`]).
pub(crate) fn read(table: &mut BTreeMap<u64, u64>, received: &[Order]) {
    for order in received {
        if let Order::PhoneModels(models) = order {
            models.apply(table);
        }
    }
}

/// The phone `table` keeps for player `me`.
pub(crate) fn own(table: &BTreeMap<u64, u64>, me: Option<PlayerId>) -> Option<u64> {
    table.get(&me?.get()).copied()
}

/// From the session thread: the server's orders of one synchronisation.
pub(crate) fn orders(received: &[Order]) {
    read(&mut told(), received);
}

/// A seat taken back: the game picks the phone again until the server says.
pub(crate) fn clear() {
    told().clear();
    romevi_game::phone_model::pin(None);
}

/// Once a frame: the player's phone pinned to the server's, and the player's ped probed while it
/// is.
pub(crate) fn tick(game: &Game, me: Option<PlayerId>, in_world: bool) {
    if !romevi_game::phone_model::supported() {
        return;
    }
    let wanted = if in_world { own(&told(), me) } else { None };
    if romevi_game::phone_model::pinned() != wanted {
        romevi_game::phone_model::pin(wanted);
    }
    if wanted.is_none() {
        return;
    }
    match game.ped() {
        Some(ped) => probe(game, ped),
        None => romevi_game::phone_model::forget_player(),
    }
}

/// The game asked which phone `ped` has, so the pin knows the player's ped.
fn probe(game: &Game, ped: Value) {
    romevi_game::phone_model::probe(|| {
        game.run(native!("_GET_MOBILE_PHONE_MODEL_FOR_PED"), &[ped]);
    });
}
