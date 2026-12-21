// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game systems the server's owner (or a resource, for this player) switched on or off
//! ([`romevi_session::features::Features::systems`]), carried out once free roam has begun:
//!
//! - **Keys** ([`controls`]): `phone`, `phone_camera`, `weapon_wheel`, `character_wheel` and
//!   `emote_wheel` off disable the game's action that opens each, every frame.
//! - **Law and stunts** ([`law`]): `police_incidents` and `stunt_jumps` off tell the game so once
//!   a second; turned on again, the game is told the opposite once.
//! - **The character** ([`body`]): `stamina` off keeps stamina from running out (on again, the
//!   game's drain is given back); focus, the special ability, is always disabled on a server.
//! - **The HUD** ([`hud`]): `money_hud` off takes the cash and the bank off the HUD, `stamina` off
//!   the stamina bar; the focus bar is always hidden.
//!
//! The map categories some systems govern (`collectibles`, `photo_ops`, the stunt jumps' icons)
//! are held by the places' own step (`crate::world::places`). `police` is carried out with the
//! wanted level in the world's settings; `robberies` is not yet active. Until the server's
//! features arrive, nothing here changes the game.

mod body;
mod controls;
mod hud;
mod law;

#[cfg(test)]
mod tests;

use std::time::Instant;

use crate::game::Game;

/// Once a frame, after the places' step. `free_roam`: the story is ended and the player is in
/// the server's world.
pub(crate) fn tick(game: &Game, free_roam: bool) {
    if !free_roam {
        return;
    }
    let Some(features) = crate::platform::features::current() else {
        return;
    };
    let now = Instant::now();
    controls::tick(game, &features);
    law::tick(game, &features, now);
    body::tick(game, &features);
    hud::tick(game, &features, now);
}

/// Leaving the server for another (a switch): each system switched off is put back as its
/// "turned on again" path does (incidents and stunt jumps told on, the stamina drain and focus
/// given back, the HUD's parts shown), then forgotten. The keys need nothing: they are held off
/// a frame at a time.
pub(crate) fn leave(game: &Game) {
    law::leave(game);
    body::leave(game);
    hud::leave(game);
    controls::clear();
}

/// Whether a system is still switched off for a server.
pub(crate) fn holds() -> bool {
    law::holds() || body::holds() || hud::holds()
}

/// The session ended: the next server says again what it wants. What the law step told the game
/// stays told until then (an off is told again within a second, an on given back once); the
/// log names the keys again.
pub(crate) fn clear() {
    controls::clear();
}
