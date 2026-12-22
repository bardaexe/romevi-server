// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' build and size, as the server keeps them (`Order::PlayerShapes`): kept from the
//! server's orders ([`orders`]) and held on each player's ped here, the local player's own
//! character or the stand-in for another player, once a frame ([`tick`]). The game's body
//! controls are `romevi_game::shape`'s; a ped gets its own build back when its player's shape
//! goes, when the player has another ped and when the session ends ([`clear`]).

mod want;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use romevi_game::image::Image;
use romevi_game::shape::Shapes;
use romevi_session::Order;
use romevi_session::shape::Shape;

/// Each player's shape as the server last told it, and whether it changed since the last frame.
#[derive(Default)]
struct Kept {
    shapes: BTreeMap<u64, Shape>,
    changed: bool,
}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
/// The shapes held on the peds here, by player.
static HELD: Mutex<Shapes<u64>> = Mutex::new(Shapes::new());

fn kept() -> MutexGuard<'static, Option<Kept>> {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

fn held() -> MutexGuard<'static, Shapes<u64>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// From the session thread: the server's orders of one synchronisation.
pub(crate) fn orders(received: &[Order]) {
    let mut guard = kept();
    let kept = guard.get_or_insert_with(Kept::default);
    for order in received {
        if let Order::PlayerShapes(told) = order {
            told.apply(&mut kept.shapes);
            kept.changed = true;
        }
    }
}

/// A seat taken back: the shapes are sent again, and the peds get their own back meanwhile.
pub(crate) fn clear() {
    *kept() = None;
    held().clear();
}

/// The shapes the server told since the last frame, if any: every player's.
fn changed() -> Option<BTreeMap<u64, Shape>> {
    let mut guard = kept();
    let kept = guard.as_mut().filter(|kept| kept.changed)?;
    kept.changed = false;
    Some(kept.shapes.clone())
}

/// Once a frame: what the server changed is asked of the held shapes, then every shape is held
/// on its player's ped here. Nothing on a game whose body control functions are not this build's.
///
/// # Safety
/// Inside the framework's script scope, on the game's main thread, in the framework's tick.
pub(crate) unsafe fn tick() {
    let Some(image) = Image::get() else {
        return;
    };
    if !romevi_game::shape::available(image) {
        return;
    }
    let mut held = held();
    if let Some(shapes) = changed() {
        want::ask_all(&mut held, &shapes);
    }
    // SAFETY: the caller's promise.
    let here = unsafe { peds(image, &held.who()) };
    // SAFETY: as above; `available` answered true.
    unsafe { held.step(image, &here, Instant::now()) };
}

/// The ped each of `players` has here: the local player's own, or a stand-in.
///
/// # Safety
/// As [`tick`].
unsafe fn peds(image: &Image, players: &[u64]) -> BTreeMap<u64, u128> {
    players
        .iter()
        .filter_map(|&player| {
            // SAFETY: the caller's promise.
            let ped = unsafe { crate::world::registry::player_ped(image, player) }?;
            Some((player, ped))
        })
        .collect()
}
