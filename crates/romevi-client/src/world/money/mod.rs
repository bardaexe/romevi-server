// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's money in the game's own: the order `money` (the player's cash and bank as the
//! server keeps them) is put in the game's wallet and bank, so its HUD, its ATMs and its shops
//! show the server's money, and what the game does with money by itself is reported (`money.moved`) for
//! the server to make or refuse ([`keep`]). The game's money code is behind [`game`]; when this
//! build's is not there, nothing is read, written or reported. A body the server gives (a skin
//! made or cleared, a spawn) is left alone a moment, then given the server's money ([`body`]).

mod body;
mod game;
mod keep;
mod late;

#[cfg(test)]
mod late_tests;
#[cfg(test)]
mod tests;

use std::sync::Mutex;
use std::time::Instant;

use romevi_session::Order;
use romevi_session::packet::ToServer;

/// The most reports kept for the server between two of its sends.
const MOST_REPORTS: usize = 16;

#[derive(Default)]
struct State {
    keeper: keep::Keeper,
    /// The server's bodies: the looks' moves into another ped, and the spawns counted here.
    body: body::BodyWatch<(u64, u64)>,
    /// How many times watching started: the player landed in the world, alive.
    spawns: u64,
    /// Whether the money was to be watched in the last frame, before a body held it back.
    was_watching: bool,
    outbox: Vec<ToServer>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(work: impl FnOnce(&mut State) -> R) -> R {
    let mut state = STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    work(state.get_or_insert_with(State::default))
}

/// The server's money orders, from the session's thread: the last one counts.
pub(crate) fn orders(received: &[Order]) {
    let last = received.iter().rev().find_map(|order| match order {
        Order::Money(money) => Some(*money),
        _ => None,
    });
    if let Some(money) = last {
        with(|state| state.keeper.told(money));
    }
}

/// The reports for the server.
pub(crate) fn requests() -> Vec<ToServer> {
    with(|state| std::mem::take(&mut state.outbox))
}

/// The session ended: the next server tells its own balances, and nothing is reported before.
pub(crate) fn clear() {
    with(|state| *state = State::default());
}

/// Once a frame. `watching`: the player is in the server's world, landed and alive.
/// `look_bodies`: how many times the server's look moved the player into another ped.
pub(crate) fn tick(game: &crate::game::Game, watching: bool, look_bodies: u64) {
    let image = game.image();
    let watching = watching && romevi_game::money::available(image);
    let mut wallet = game::GameWallet::new(image);
    let now = Instant::now();
    with(|state| {
        if watching && !state.was_watching {
            state.spawns += 1;
        }
        state.was_watching = watching;
        let settled = state.body.settled((look_bodies, state.spawns), now);
        let report = state.keeper.frame(&mut wallet, watching && settled, now);
        if let Some(report) = report
            && state.outbox.len() < MOST_REPORTS
        {
            state.outbox.push(report);
        }
    });
}
