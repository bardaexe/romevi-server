// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's ammunition, this game's side: the server holds it (`Order::Ammo`), the game shows
//! it and fires at once. What the server gives and takes is put in the game; what this game's own
//! world gives or takes is told to the server ([`keep`]). The game's natives are behind [`game`].
mod game;
mod keep;
#[cfg(test)]
mod tests;

use std::sync::Mutex;
use std::time::Instant;

use keep::Quiver;
use romevi_session::Order;
use romevi_session::packet::ToServer;

/// The most words kept for the server between two of its sends.
const MOST_KEPT: usize = 64;

#[derive(Default)]
struct State {
    keeper: keep::Keeper,
    outbox: Vec<ToServer>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(work: impl FnOnce(&mut State) -> R) -> R {
    let mut state = STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    work(state.get_or_insert_with(State::default))
}

/// The server's ammunition orders, from the session's thread.
pub(crate) fn orders(received: &[Order]) {
    let told = received.iter().filter_map(|order| match order {
        Order::Ammo(ammo) => Some(ammo.clone()),
        _ => None,
    });
    let told: Vec<_> = told.collect();
    if !told.is_empty() {
        with(|state| told.into_iter().for_each(|ammo| state.keeper.told(ammo)));
    }
}

/// The local player fired `weapon` this frame, by one pull of the trigger: its number.
pub(super) fn pulled(weapon: u32) -> u8 {
    with(|state| state.keeper.pulled(weapon, Instant::now()))
}

/// The number of the last pull: hits that come after their shot are its.
pub(super) fn last_pull() -> u8 {
    with(|state| state.keeper.last_pull())
}

/// The local player launched or threw a projectile of `weapon`.
pub(super) fn launched(weapon: u32) {
    with(|state| state.keeper.launched(weapon, Instant::now()));
}

/// What to tell the server, before the shots it is about.
pub(crate) fn requests() -> Vec<ToServer> {
    with(|state| std::mem::take(&mut state.outbox))
}

/// The session ended: the next server starts from its own count.
pub(crate) fn clear() {
    with(|state| *state = State::default());
}

/// None of the rounds `weapon` takes are left to the player: they were the last server's, or come
/// from their story. Whether it takes any.
pub(crate) fn empty(game: &crate::game::Game, weapon: u32) -> bool {
    let mut quiver = game::GameQuiver::new(game);
    let ammo = quiver.type_of(weapon).unwrap_or(0);
    if ammo != 0 {
        quiver.set(ammo, 0);
    }
    ammo != 0
}

/// Once a frame. `watching`: the player is in the server's world, landed and alive.
pub(crate) fn tick(game: &crate::game::Game, watching: bool) {
    with(|state| {
        let mut quiver = game::GameQuiver::new(game);
        let said = state.keeper.frame(&mut quiver, watching, Instant::now());
        let room = MOST_KEPT.saturating_sub(state.outbox.len());
        state.outbox.extend(said.into_iter().take(room));
    });
}
