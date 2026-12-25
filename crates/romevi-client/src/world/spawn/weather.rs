// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's weather over the game's own. `SET_CURR_WEATHER_STATE` holds what it is given (the game
//! says its weather is frozen) until it is called with `enabled` off: from then on the game's own
//! cycle goes on from the weather it has. So the game's weather is read before a server's first, and put
//! back when no server sets one any more: on leaving, and in a routing bucket without a weather.

use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};

use crate::game::{Game, native};

/// The game's own weather before the server's: what it came from and goes to.
static OWN: Mutex<Option<(u32, u32)>> = Mutex::new(None);

/// What `SET_CURR_WEATHER_STATE` is told: the two weathers, the second's share, and whether it holds.
fn told((from, to): (u32, u32), share: f32, held: bool) -> [Value; 4] {
    [json!(from), json!(to), json!(share), json!(held)]
}

/// The server's weather `state`, or none: the game has its own.
pub(super) fn show(game: &Game, state: Option<(u32, u32, f32)>) {
    let Some((from, to, share)) = state else {
        return give_back(game);
    };
    {
        let mut own = OWN.lock().unwrap_or_else(PoisonError::into_inner);
        if own.is_none() {
            *own = now(game);
        }
    }
    let arguments = told((from, to), share, true);
    game.run(native!("SET_CURR_WEATHER_STATE"), &arguments);
}

/// The game's own weather back, when a server's is there.
pub(super) fn give_back(game: &Game) {
    let own = OWN.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(own) = own {
        game.run(
            native!("SET_CURR_WEATHER_STATE"),
            &told(own, super::environment::HOLDING, false),
        );
        tracing::info!("weather: the game's own again ({:08X})", own.0);
    }
}

/// The weather the game has: 32-bit hashes, which it may give signed.
fn now(game: &Game) -> Option<(u32, u32)> {
    let from = game.int(native!("GET_PREV_WEATHER_TYPE_HASH_NAME"), &[])?;
    let to = game.int(native!("GET_NEXT_WEATHER_TYPE_HASH_NAME"), &[])?;
    Some((from as u32, to as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_s_weather_is_held_and_the_game_s_own_is_let_go() {
        let table = romevi_natives::table();
        let native = table.find("SET_CURR_WEATHER_STATE").unwrap();
        for held in [true, false] {
            let arguments = told((1, 2), 0.5, held);
            romevi_natives::prepare(native, &arguments).unwrap();
            assert_eq!(arguments[3], json!(held));
        }
    }
}
