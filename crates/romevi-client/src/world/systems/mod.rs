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
//! - **The game's screens** ([`screens`]): `game_hud` and `minimap` off take the game's HUD movie
//!   or its minimap off the screen whole, and put them back when on again or once the session
//!   has ended.
//! - **The death look** ([`effects`]): `death_filter` off stops the game's death look while the
//!   player is dead and shortly after.
//! - **The minimap kept on** ([`minimap`]): `minimap_auto_hide` off keeps the minimap on when the
//!   player stands still.
//! - **The story's doors** ([`doors`]): `story_door_locks` off opens the doors the story keeps
//!   locked, except those the server locks.
//!
//! When one of these last five changes, or the player dies, the census logs what the game shows:
//! its movies, its running effects, the player's minimap setting and its locked doors.
//!
//! The map categories some systems govern (`collectibles`, `photo_ops`, the stunt jumps' icons)
//! are held by the places' own step (`crate::world::places`). `police` is carried out with the
//! wanted level in the world's settings; `robberies` is not yet active. Until the server's
//! features arrive, nothing here changes the game.

mod body;
mod controls;
mod doors;
mod effects;
mod hud;
mod law;
mod minimap;
mod screens;

#[cfg(test)]
mod screen_tests;
#[cfg(test)]
mod tests;

use std::sync::Mutex;
use std::time::Instant;

use romevi_session::features::Features;

use crate::game::Game;

/// The systems of the census, in [`romevi_session::features::SYSTEMS`]' terms.
pub(super) const CENSUS_SYSTEMS: [&str; 5] = [
    "game_hud",
    "minimap",
    effects::SYSTEM,
    minimap::SYSTEM,
    doors::SYSTEM,
];

/// The census systems' values when the census was last logged.
static CENSUS: Mutex<Option<[bool; CENSUS_SYSTEMS.len()]>> = Mutex::new(None);

/// The census systems' values in `features`.
pub(super) fn census_values(features: &Features) -> [bool; CENSUS_SYSTEMS.len()] {
    CENSUS_SYSTEMS.map(|system| features.system(system))
}

/// Once a frame, after the places' step. `free_roam`: the story is ended and the player is in
/// the server's world.
pub(crate) fn tick(game: &Game, free_roam: bool) {
    let now = Instant::now();
    let features = crate::platform::features::current().filter(|_| free_roam);
    // Outside free roam or a session, the screens' movies are given back.
    screens::tick(game, features.as_ref(), now);
    let Some(features) = features else {
        return;
    };
    controls::tick(game, &features);
    law::tick(game, &features, now);
    body::tick(game, &features);
    hud::tick(game, &features, now);
    effects::tick(game, &features, now);
    minimap::tick(game, &features, now);
    doors::tick(game, &features, now);
    census_on_change(game, &features);
}

/// The census, when one of its systems changed.
fn census_on_change(game: &Game, features: &Features) {
    let values = census_values(features);
    let Ok(mut last) = CENSUS.lock() else {
        return;
    };
    if last.replace(values).is_some_and(|last| last != values) {
        census(game);
    }
}

/// Log what the game shows: its movies, its running effects, the player's minimap setting and
/// its locked doors.
fn census(game: &Game) {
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

/// The session ended: the next server says again what it wants. What the law step told the game
/// stays told until then (an off is told again within a second, an on given back once); the
/// log names the keys again.
pub(crate) fn clear() {
    controls::clear();
}
