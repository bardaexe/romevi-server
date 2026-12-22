// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game systems the server's owner (or a resource, for this player) switched on or off
//! ([`romevi_session::features::Features::systems`]), carried out once free roam has begun:
//!
//! - **Keys** ([`controls`]): `phone`, `phone_camera`, `weapon_wheel` and `emote_wheel` off
//!   disable the game's action that opens each, every frame; the story's character wheel is
//!   disabled so on every server.
//! - **Law and stunts** ([`law`]): `police_incidents` and `stunt_jumps` off tell the game so once
//!   a second; turned on again, the game is told the opposite once.
//! - **The character** ([`body`]): `stamina` off keeps stamina from running out (on again, the
//!   game's drain is given back); focus, the special ability, is always disabled on a server.
//! - **The HUD** ([`hud`]): `money_hud` off takes the cash and the bank off the HUD, `health_hud`
//!   off the health bar, `stamina` off the stamina bar; the focus bar is always hidden.
//! - **Trunks** ([`trunks`]): `trunk_loot` off empties the stock items of every car's trunk in
//!   the game, a census of its vehicles at a time ([`census`]).
//! - **Bodies** ([`bodies`]): `body_loot` off closes everyone who is dead or knocked out to a
//!   search, a census at a time; `weapon_drops` off keeps their weapons from falling.
//! - **The game's prompts** ([`prompts`]): `vehicle_call_prompt`, `trunk_prompt` and the others
//!   off switch the game's own player actions they name off, once a second.
//! - **The Wasted screen** ([`wasted`]): `wasted_screen` off hides its text and its red screen
//!   while the player is dead.
//! - **Unlocks** ([`unlocks`]): `unlock_weapons`, `unlock_clothing` and the others open what the
//!   game locks behind story progress; off, the game's own locks count.
//!
//! The map categories some systems govern (`collectibles`, `photo_ops`, `personal_vehicles`, the
//! stunt jumps' icons, `rentals`) are held by the places' own step (`crate::world::places`). `police` is carried out with the
//! wanted level in the world's settings, `reduced_vehicle_damage` with the player's own game
//! settings (`crate::frame::game_settings`); `robberies` is not yet active. Until the server's
//! features arrive, nothing here changes the game.

mod bodies;
mod body;
mod controls;
mod hud;
mod law;
mod prompts;
mod trunks;
mod unlocks;
mod wasted;

#[cfg(test)]
mod tests;

use std::time::Instant;

use romevi_session::features::Features;

use crate::game::Game;
use crate::game::census::Population;

/// Once a frame, after the places' step. `free_roam`: the story is ended and the player is in
/// the server's world.
pub(crate) fn tick(game: &Game, free_roam: bool) {
    unlocks::tick(game.image(), free_roam);
    if !free_roam {
        wasted::release();
        bodies::release();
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
    bodies::tick(&features);
}

/// After each census of the game's population (`population`, when one was taken this frame), in
/// free roam: the trunks' and the bodies' steps.
pub(crate) fn census(game: &Game, free_roam: bool, population: Option<&Population>) {
    let Some(population) = population.filter(|_| free_roam) else {
        return;
    };
    let Some(features) = crate::platform::features::current() else {
        return;
    };
    if let Ok(vehicles) = &population.vehicles {
        trunks::tick(game, features.system("trunk_loot"), vehicles);
    }
    if let Ok(peds) = &population.peds {
        bodies::census(game, features.system(bodies::BODY_LOOT), peds);
    }
}

/// The server's features arrived, on the session's thread.
pub(crate) fn received(features: Option<&Features>) {
    unlocks::received(features);
}

/// Leaving the server for another (a switch): each system switched off is put back as its
/// "turned on again" path does (incidents and stunt jumps told on, the stamina drain and focus
/// given back, the HUD's parts and the prompts shown), then forgotten. The keys need nothing: they are held off
/// a frame at a time.
pub(crate) fn leave(game: &Game) {
    law::leave(game);
    body::leave(game);
    hud::leave(game);
    prompts::leave(game);
    clear();
}

/// Once a frame while the world is put back: the bodies closed to a search are opened again.
pub(crate) fn give_back(game: &Game) {
    bodies::give_back(game);
}

/// Whether a body is still closed to a search.
pub(crate) fn giving_back() -> bool {
    bodies::holds()
}

/// Whether a system is still switched off for a server.
pub(crate) fn holds() -> bool {
    law::holds() || body::holds() || hud::holds() || prompts::holds() || bodies::holds()
}

/// The session ended: the next server says again what it wants. What the law step told the game
/// stays told until then (an off is told again within a second, an on given back once); the
/// log names the keys again.
pub(crate) fn clear() {
    controls::clear();
    trunks::clear();
    unlocks::clear();
    bodies::release();
    wasted::release();
}
