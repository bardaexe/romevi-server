// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The character attribute ranks the server keeps for this player (`Order::AttributeRanks`):
//! kept ([`orders`]) and put on the player's character until the game reads them back, again on
//! each new character (a spawn, a skin), and given back to the rank the game had when the server
//! drops one or the session ends ([`keep`]). The game's natives are behind [`keep::Character`]
//! ([`game`]).
//!
//! Not yet checked in the game: whether `GET_ATTRIBUTE_RANK` reads the base rank that
//! `SET_ATTRIBUTE_BASE_RANK` writes (or one with a bonus), and whether the game's own scripts
//! set a rank back.

mod game;
mod keep;

#[cfg(test)]
mod keep_tests;

use std::sync::Mutex;
use std::time::Instant;

use romevi_session::Order;

use crate::game::Game;

static KEPT: Mutex<Option<keep::Ranks>> = Mutex::new(None);

fn with<T>(change: impl FnOnce(&mut keep::Ranks) -> T) -> T {
    let mut kept = KEPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    change(kept.get_or_insert_with(keep::Ranks::default))
}

/// From the session thread: the server's attribute orders of one turn; the newest counts.
pub(crate) fn orders(received: &[Order]) {
    let newest = received.iter().rev().find_map(|order| match order {
        Order::AttributeRanks(ranks) => Some(ranks.checked()),
        _ => None,
    });
    if let Some(ranks) = newest {
        tracing::info!(
            "the server keeps {} attribute rank(s) for this player",
            ranks.len()
        );
        with(|kept| kept.told(ranks, Instant::now()));
    }
}

/// The session ended: what this game put on is given back at the next frame.
pub(crate) fn clear() {
    with(keep::Ranks::ended);
}

/// Whether a rank of a server is still on the character, or waits to be given back.
pub(crate) fn holds() -> bool {
    with(|kept| kept.holds())
}

/// Once a frame, in the world or not (a give-back runs after the session): the kept ranks put
/// on the player's character.
pub(crate) fn tick(game: &Game) {
    let mut character = game::GameCharacter::new(game);
    match with(|kept| kept.frame(&mut character, Instant::now())) {
        keep::Outcome::Nothing => {}
        keep::Outcome::Settled => tracing::info!("the game reads back every attribute rank"),
        keep::Outcome::GaveUp => tracing::warn!(
            "the game did not read back every attribute rank within {} seconds",
            keep::TRY_FOR.as_secs()
        ),
    }
}
