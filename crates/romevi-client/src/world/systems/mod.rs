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
//! - **Aim help** ([`aim`]): the game's lock-on mode as the server says (`aim_assist` and its
//!   preset), told on a change and once a second; the player's own again as soon as none is said.
//!   The rest of the help is `crate::frame::aim_assist`'s.
//! - **The character** ([`body`]): `stamina` off keeps stamina from running out (on again, the
//!   game's drain is given back); focus, the special ability, is always disabled on a server.
//! - **The HUD** ([`hud`]): `money_hud` off takes the cash and the bank off the HUD, `health_hud`
//!   off the health bar, `stamina` off the stamina bar, `vehicle_name_hud` off the card with a
//!   car's make and name over the minimap (where the game's HUD is laid out as expected); the
//!   focus bar is always hidden.
//! - **Trunks** ([`trunks`]): `trunk_loot` off empties the stock items of every car's trunk in
//!   the game, a census of its vehicles at a time ([`census`]).
//! - **Bodies** ([`bodies`]): `body_loot` off closes everyone who is dead or knocked out to a
//!   search, a census at a time; `weapon_drops` off keeps their weapons from falling.
//! - **The world's items** ([`world_loot`]): `world_loot` off hides the items the game lays out in
//!   the world to take, and empties its registers and safes; `gun_shop_loot`, `jewelry_store_loot`,
//!   `shop_loot`, `register_loot` and `safe_loot` each decide for their place.
//! - **The game's prompts** ([`prompts`]): `vehicle_call_prompt`, `trunk_prompt` and the others
//!   off switch the game's own player actions they name off, once a second.
//! - **The Wasted screen** ([`wasted`]): `wasted_screen` off hides its text and its red screen
//!   while the player is dead.
//! - **Unlocks** ([`unlocks`]): `unlock_weapons`, `unlock_clothing` and the others open what the
//!   game locks behind story progress; off, the game's own locks count.
//! - **The radio** ([`radio`]): `unlock_radio` opens the station and the track lists the story adds
//!   later; off, what was opened is locked again.
//! - **The game's screens** ([`screens`]): `game_hud` and `minimap` off take the game's HUD movie
//!   or its minimap off the screen whole, and put them back when on again or once the session
//!   has ended.
//! - **The death look** ([`effects`]): `death_filter` off, or `death_system` off, stops the game's death look while the
//!   player is dead and shortly after.
//! - **The minimap kept on** ([`minimap`]): `minimap_auto_hide` off keeps the minimap on when the
//!   player stands still.
//! - **The story's doors** ([`doors`]): the doors the story keeps locked are open, always, except
//!   those the server locks.
//!
//! When one of the last four of these switches changes, or the player dies, the log says what the game shows:
//! its movies, its running effects, the player's minimap setting and its locked doors.
//!
//! The map categories some systems govern (`collectibles`, `photo_ops`, `personal_vehicles`, the
//! stunt jumps' icons, `rentals`) are held by the places' own step (`crate::world::places`). `police` is carried out with the
//! wanted level in the world's settings, `reduced_vehicle_damage` with the player's own game
//! settings (`crate::frame::game_settings`); `robberies` is not yet active. Until the server's
//! features arrive, nothing here changes the game.

mod aim;
mod bodies;
mod body;
mod body_game;
mod controls;
mod doors;
mod effects;
mod hud;
mod law;
mod minimap;
mod prompts;
mod radio;
mod radio_lists;
mod screens;
mod trunks;
mod unlocks;
mod wasted;
mod world_loot;

#[cfg(test)]
mod aim_tests;
#[cfg(test)]
mod body_tests;
#[cfg(test)]
mod radio_tests;
#[cfg(test)]
mod screen_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod world_loot_tests;

pub(crate) use aim::refused as aim_mode_refused;

use std::sync::Mutex;
use std::time::Instant;

use romevi_session::Order;
use romevi_session::features::Features;

use crate::game::Game;
use crate::game::census::Population;

/// The systems whose change logs what the game shows, in [`romevi_session::features::SYSTEMS`]' terms.
pub(super) const SHOWN_SYSTEMS: [&str; 4] =
    ["game_hud", "minimap", effects::SYSTEM, minimap::SYSTEM];

/// The values of [`SHOWN_SYSTEMS`] when they were last looked at.
static SHOWN: Mutex<Option<[bool; SHOWN_SYSTEMS.len()]>> = Mutex::new(None);

/// The values of [`SHOWN_SYSTEMS`] in `features`.
pub(super) fn shown_values(features: &Features) -> [bool; SHOWN_SYSTEMS.len()] {
    SHOWN_SYSTEMS.map(|system| features.system(system))
}

/// Once a frame, after the places' step. `free_roam`: the story is ended and the player is in
/// the server's world.
pub(crate) fn tick(game: &Game, free_roam: bool) {
    unlocks::tick(game.image(), free_roam);
    let now = Instant::now();
    if !free_roam {
        wasted::release();
        bodies::release();
    }
    let features = crate::platform::features::current().filter(|_| free_roam);
    // Outside free roam or a session, the lock-on mode, the screens' movies, the doors' and the
    // radio's locks are given back.
    aim::tick(game, features.as_ref(), now);
    let above = crate::world::sky::is_above();
    screens::tick(game, features.as_ref(), above, now);
    doors::tick(game, features.is_some(), now);
    radio::tick(game, features.as_ref(), now);
    let Some(features) = features else {
        return;
    };
    controls::tick(game, &features);
    law::tick(game, &features, now);
    body::tick(game, &features);
    hud::tick(game, &features, now);
    prompts::tick(game, &features, now);
    wasted::tick(game, &features);
    bodies::tick(&features);
    world_loot::tick(game, world_loot::On::of(&features), now);
    effects::tick(game, &features, now);
    minimap::tick(game, &features, now);
    log_shown_on_change(game, &features);
}

/// What the game shows logged, when one of [`SHOWN_SYSTEMS`] changed.
fn log_shown_on_change(game: &Game, features: &Features) {
    let values = shown_values(features);
    let Ok(mut last) = SHOWN.lock() else {
        return;
    };
    if last.replace(values).is_some_and(|last| last != values) {
        log_shown(game);
    }
}

/// Log what the game shows: its movies, its running effects, the player's minimap setting and
/// its locked doors.
fn log_shown(game: &Game) {
    let image = game.image();
    let setting = romevi_game::screens::minimap_setting(image)
        .map_or_else(|| "unknown".to_owned(), |setting| setting.to_string());
    let locked = romevi_game::doors::locked(image)
        .map_or_else(|| "unknown".to_owned(), |locked| locked.to_string());
    tracing::info!(
        "screens: movies {:?}; effects {}; minimap setting {setting}; locked doors {locked}",
        screens::names(game),
        effects::listed(&romevi_game::effects::running(image))
    );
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

/// The server's orders for the systems, on the session's thread, after the features among them
/// were kept (`crate::world::features`).
pub(crate) fn orders(received: &[Order]) {
    if received
        .iter()
        .any(|order| matches!(order, Order::Features(_)))
    {
        unlocks::received(crate::platform::features::current().as_ref());
    }
    unlocks::orders(received);
}

/// Leaving the server for another (a switch): each system switched off is put back as its
/// "turned on again" path does (incidents and stunt jumps told on, the stamina drain and focus
/// given back, the HUD's parts and the prompts shown, the HUD's and the minimap's movies put back,
/// the minimap the player's again), then forgotten. The keys need nothing: they are held off a
/// frame at a time. The story's doors get their locks back over the next frames ([`give_back`]).
pub(crate) fn leave(game: &Game) {
    aim::tick(game, None, Instant::now());
    law::leave(game);
    body::leave(game);
    hud::leave(game);
    prompts::leave(game);
    screens::leave(game, Instant::now());
    minimap::leave(game);
    clear();
}

/// Once a frame while the world is put back: the bodies closed to a search are opened again, the
/// world's items are shown and its safes filled, the story's doors and the radio get their locks
/// back, and a movie, the stamina drain or focus the game did not take back is tried again.
pub(crate) fn give_back(game: &Game) {
    body::give_back(game);
    bodies::give_back(game);
    world_loot::give_back(game);
    doors::give_back(game);
    radio::give_back(game, Instant::now());
    screens::tick(game, None, false, Instant::now());
}

/// Whether a body is still closed to a search, an item hidden, a safe emptied, a story door or the
/// radio without a lock, a movie off the screen, or the character without its stamina drain or focus.
pub(crate) fn giving_back() -> bool {
    body::holds()
        || bodies::holds()
        || world_loot::holds()
        || doors::holds()
        || radio::holds()
        || screens::holds()
}

/// Whether a system is still switched off for a server.
pub(crate) fn holds() -> bool {
    aim::holds()
        || law::holds()
        || body::holds()
        || hud::holds()
        || prompts::holds()
        || minimap::holds()
        || giving_back()
}

/// The session ended: the next server says again what it wants. What the law step told the game
/// stays told until then (an off is told again within a second, an on given back once); the
/// log names the keys again.
pub(crate) fn clear() {
    controls::clear();
    trunks::clear();
    unlocks::clear();
    bodies::release();
    world_loot::clear();
    wasted::release();
    effects::clear();
    if let Ok(mut shown) = SHOWN.lock() {
        *shown = None;
    }
}
