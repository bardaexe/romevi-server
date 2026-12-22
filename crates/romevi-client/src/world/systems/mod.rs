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
//! - **The HUD** ([`hud`]): `money_hud` off takes the cash and the bank off the HUD, `health_hud`
//!   off the health bar, `stamina` off the stamina bar; the focus bar is always hidden.
//! - **Trunks** ([`trunks`]): `trunk_loot` off empties the stock items of every car's trunk in
//!   the game, a census of its vehicles at a time ([`census`]).
//! - **The game's prompts** ([`prompts`]): `vehicle_call_prompt`, `trunk_prompt` and the others
//!   off switch the game's own player actions they name off, once a second.
//! - **The Wasted screen** ([`wasted`]): `wasted_screen` off hides its text and its red screen
//!   while the player is dead.
//!
//! The map categories some systems govern (`collectibles`, `photo_ops`, `personal_vehicles`, the
//! stunt jumps' icons, `rentals`) are held by the places' own step (`crate::world::places`). `police` is carried out with the
//! wanted level in the world's settings, `reduced_vehicle_damage` with the player's own game
//! settings (`crate::frame::game_settings`); `robberies` is not yet active. Until the server's
//! features arrive, nothing here changes the game.

mod body;
mod controls;
mod hud;
mod law;
mod prompts;
mod trunks;
mod wasted;

#[cfg(test)]
mod tests;

use std::time::Instant;

use crate::game::Game;
use crate::game::census::Population;

/// Once a frame, after the places' step. `free_roam`: the story is ended and the player is in
/// the server's world.
pub(crate) fn tick(game: &Game, free_roam: bool) {
    if !free_roam {
        wasted::release();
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
    prompts::tick(game, &features, now);
    wasted::tick(game, &features);
}

/// After each census of the game's population (`population`, when one was taken this frame), in
/// free roam: the trunks' step.
pub(crate) fn census(game: &Game, free_roam: bool, population: Option<&Population>) {
    let Some(Ok(vehicles)) = population.map(|population| &population.vehicles) else {
        return;
    };
    if !free_roam {
        return;
    }
    let Some(features) = crate::platform::features::current() else {
        return;
    };
    trunks::tick(game, features.system("trunk_loot"), vehicles);
}

/// The session ended: the next server says again what it wants. What the law step told the game
/// stays told until then (an off is told again within a second, an on given back once); the
/// log names the keys again.
pub(crate) fn clear() {
    controls::clear();
    trunks::clear();
    wasted::release();
}
