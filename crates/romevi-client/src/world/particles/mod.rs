// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's particle effects resources play (protocol 41). The server gives this game the
//! one-shots near its player (`particlePlay`) and the loops near it (`particlesPut`), and tells
//! it when one stops or leaves its reach (`particlesStop`); the session thread hands them over as
//! they come ([`orders`]), and the game's frame plays, starts and ends the game's own to match
//! ([`tick`]). Nothing about them goes back to the server, and this game never shares an effect
//! of its own.

use std::sync::Mutex;
use std::time::Instant;

use romevi_session::Order;

use crate::game::Game;

mod game;
pub(crate) mod keep;
#[cfg(test)]
mod tests;

static EFFECTS: Mutex<Option<keep::Effects>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut keep::Effects) -> T) -> T {
    let mut effects = EFFECTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f(effects.get_or_insert_with(keep::Effects::default))
}

/// One order from the server, at `now`; others are not this feature's.
pub(crate) fn take(effects: &mut keep::Effects, order: &Order, now: Instant) {
    match order {
        Order::ParticlePlay(play) if play.look.check() => effects.play(play.clone(), now),
        Order::ParticlesPut(put) => {
            for effect in put.effects.iter().filter(|effect| effect.look.check()) {
                effects.put(effect.clone());
            }
        }
        Order::ParticlesStop(stop) => effects.stop(&stop.ids, stop.at_once),
        _ => {}
    }
}

/// The server's orders, on the session thread: the particle effects' are kept for the frame.
pub(crate) fn orders(received: &[Order]) {
    let ours = received.iter().any(|order| {
        matches!(
            order,
            Order::ParticlePlay(_) | Order::ParticlesPut(_) | Order::ParticlesStop(_)
        )
    });
    if ours {
        let now = Instant::now();
        with(|effects| received.iter().for_each(|order| take(effects, order, now)));
    }
}

/// The session started over: the game's effects end at the next frame.
pub(crate) fn clear() {
    with(keep::Effects::clear);
}

/// Leaving the server for another (a switch): every effect ends in the game now, and what the game
/// loaded for them is let go.
pub(crate) fn leave(game: &Game) {
    clear();
    tick(game, false);
    let mut natives = game::GameParticles { game };
    with(|effects| effects.release_all(&mut natives));
}

/// Whether an effect of a server is still given, or still in the game.
pub(crate) fn holds() -> bool {
    with(|effects| effects.held())
}

/// Once a frame: the game's effects brought in line. Out of the world the game runs none.
pub(crate) fn tick(game: &Game, in_world: bool) {
    let mut natives = game::GameParticles { game };
    let now = Instant::now();
    with(|effects| effects.frame(&mut natives, in_world, now));
}
