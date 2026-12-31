// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether resources made the local player invincible, frozen or cuffed (`Order::Condition`):
//! kept from the server's orders ([`orders`]) and applied to the local ped, and to the vehicle
//! the player drives while frozen, every [`keep::CHECK_EVERY`] and at once on a new ped (a
//! respawn, a new look's ped) ([`keep`]). The game's natives are behind [`keep::Body`]
//! ([`game`]).

mod game;
mod keep;
mod orders;

#[cfg(test)]
mod keep_tests;

use std::sync::Mutex;
use std::time::Instant;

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

/// Once a frame while the player is in the world: the kept condition applied to the local ped
/// the frame read, and to the vehicle they drive.
pub(crate) fn tick(game: &Game, reading: Option<&Reading>, in_world: bool) {
    let Some(reading) = reading.filter(|_| in_world) else {
        return;
    };
    let here = game::here(reading);
    let mut body = game::GameBody::new(game);
    with(|kept| kept.frame(&mut body, here, Instant::now()));
}

/// Leaving the server for another (a switch): what a resource put on the player is taken off,
/// and the vehicle frozen with them is let go.
pub(crate) fn leave(game: &Game) {
    clear();
    let here = crate::game::local::read(game)
        .as_ref()
        .map_or_else(Default::default, game::here);
    with(|kept| kept.frame(&mut game::GameBody::new(game), here, Instant::now()));
}

/// Whether a server's condition is still on the player or on a vehicle.
pub(crate) fn holds() -> bool {
    with(|kept| kept.holds())
}

/// Whether the server said resources keep the player cuffed: an arrest's release leaves the
/// cuffs on.
pub(crate) fn cuffs() -> bool {
    with(|kept| kept.cuffs())
}
