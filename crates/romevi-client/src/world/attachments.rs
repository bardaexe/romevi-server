// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The attachments resources put on the weapon the server gave a player
//! (`Order::WeaponAttachments`): kept by player ([`orders`]), and put on that player's weapon
//! object in this game, the local player's own and each stand-in's, whenever one is missing
//! ([`keep`]). Attachments this game put on and a newer list drops are taken off again. The
//! game's natives are behind [`keep::Armoury`] ([`game`]).

mod game;
mod keep;
mod orders;

#[cfg(test)]
mod keep_tests;

use std::sync::Mutex;
use std::time::Instant;

use romevi_session::PlayerId;

pub(crate) use orders::{clear, orders};

use crate::game::Game;

static KEPT: Mutex<Option<keep::Attachments>> = Mutex::new(None);

fn with<T>(change: impl FnOnce(&mut keep::Attachments) -> T) -> T {
    let mut kept = KEPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    change(kept.get_or_insert_with(keep::Attachments::default))
}

/// Once a frame: the kept attachments put on the weapons in hand, every
/// [`keep::CHECK_EVERY`].
pub(crate) fn tick(game: &Game, me: Option<PlayerId>, in_world: bool) {
    if !in_world {
        return;
    }
    let mut armoury = game::GameArmoury::new(game, me);
    with(|kept| kept.frame(&mut armoury, Instant::now()));
}

/// Whether the server's weapon attachments are still kept (a switch clears them with the
/// session's other orders).
pub(crate) fn holds() -> bool {
    with(|kept| kept.holds())
}
