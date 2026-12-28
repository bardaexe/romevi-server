// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Leaving the server for another (a switch): what the server's spawns and world settings did
//! to the game is put back as the game had it, and the spawn's state starts over, so the next
//! server's first spawn is a join's.

use serde_json::{Value, json};

use crate::game::{Game, NamedNative, native};

use super::{arrest, arrival, parked, police, travel};

/// The world settings given back: the clock runs on its own again, and what resources set of the weather
/// is let go. The server's own weather is [`super::weather`]'s.
pub(super) fn settings_back() -> Vec<(&'static NamedNative, Vec<Value>)> {
    vec![
        (native!("PAUSE_CLOCK"), vec![json!(false), json!(false)]),
        (native!("CLEAR_OVERRIDE_WEATHER"), Vec::new()),
        (native!("CLEAR_WEATHER_TYPE_PERSIST"), Vec::new()),
    ]
}

/// A trip under way ends where the player is (unfrozen, the focus cleared), the game's own
/// most wanted level is given back, the world settings are let go, the arrival's fade lifted,
/// and the orders, the arrival and an arrest followed forgotten.
pub(crate) fn leave(game: &Game) {
    travel::tick(game, false);
    parked::let_go(game);
    police::wanted(game, true);
    arrest::clear();
    for (native, args) in settings_back() {
        game.run(native, &args);
    }
    super::weather::give_back(game);
    arrival::fade_in(game);
    super::orders::clear();
    arrival::reset();
}

/// Whether a trip, the arrival's fade or the forced wanted level of a server is still on.
pub(crate) fn holds() -> bool {
    travel::going() || arrival::faded() || police::forced()
}
