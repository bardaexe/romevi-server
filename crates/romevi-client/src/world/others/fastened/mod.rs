// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players resources fastened to a player or a shared entity (`Order::Fastened`): kept from the
//! server's orders ([`orders`]) and applied in this game every [`keep::CHECK_EVERY`] ([`keep`]):
//! the subject's ped here (the local ped, or a stand-in) attached to the target's here (the local
//! ped, a stand-in, a shared ped's, vehicle's or object's copy) once both are here, and let go
//! when the server clears it or the target is gone here. A stand-in fastened here is not moved
//! after its samples (`registry::write_fastened`, read by `world/others`). The game's natives are
//! behind [`keep::Scene`] ([`game`]).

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
use crate::game::local::Reading;

static KEPT: Mutex<Option<keep::Kept>> = Mutex::new(None);

fn with<T>(change: impl FnOnce(&mut keep::Kept) -> T) -> T {
    let mut kept = KEPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    change(kept.get_or_insert_with(keep::Kept::default))
}

/// Leaving the server for another (a switch): whoever is attached here is let go at once.
pub(crate) fn leave(game: &Game) {
    let mut scene = game::GameScene::new(game, None, None);
    with(|kept| kept.leave(&mut scene));
    crate::world::registry::write_fastened(Vec::new());
}

/// Whether an attachment of a server is still here.
pub(crate) fn holds() -> bool {
    with(|kept| kept.holds())
}

/// Once a frame while the player is in the world: the kept fastenings applied to what this game
/// has of each, and the stand-ins fastened here written for the motion follower.
pub(crate) fn tick(game: &Game, me: Option<PlayerId>, reading: Option<&Reading>, in_world: bool) {
    if !in_world {
        return;
    }
    let mut scene = game::GameScene::new(game, me, reading);
    let carried = with(|kept| kept.frame(&mut scene, Instant::now()));
    if let Some(carried) = carried {
        crate::world::registry::write_fastened(carried);
    }
}
