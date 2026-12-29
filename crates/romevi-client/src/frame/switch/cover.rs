// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The switch's cover: the framework's UI hidden and its input withheld (`crate::platform::join`), the
//! camera over the sky and the game's own loading screen (`crate::world::sky`), and a small line that says
//! what goes on (`crate::pages::notice`).

use crate::game::Game;
use crate::platform::join::{self, Cover};
use crate::world::sky;

/// The cover's words while the game joins `name`.
pub(crate) fn joining(name: &str) -> [String; 2] {
    [format!("Joining {name}"), "Leaving the server".to_owned()]
}

/// The cover's words while the game joins `name` from single player.
pub(crate) fn entering(name: &str) -> [String; 2] {
    [
        format!("Joining {name}"),
        "Your story stays at its last save".to_owned(),
    ]
}

/// The cover's words while the player's story cannot be left yet, and why.
pub(crate) fn waiting(name: &str, why: &str) -> [String; 2] {
    [format!("Joining {name}"), why.to_owned()]
}

/// The cover's words once a switch to `name` failed: the launcher restarts the game.
pub(crate) fn restarting(name: &str) -> [String; 2] {
    [
        format!("Restarting the game to join {name}"),
        "The switch could not be finished in place".to_owned(),
    ]
}

/// The cover's words while the launcher restarts the game into single player.
pub(crate) fn leaving() -> [String; 2] {
    [
        "Restarting into single player".to_owned(),
        "Leaving the server".to_owned(),
    ]
}

/// The cover's words while the game tries once more to get on the server.
pub(crate) fn again() -> [String; 2] {
    ["Joining again".to_owned(), String::new()]
}

/// Hide the framework's UI and say `lines`, with the game's picture as it is: from any thread.
pub(crate) fn draw(lines: [String; 2]) {
    join::set_covered(true);
    join::set_cover(Cover::Line);
    crate::pages::notice::cover(lines);
}

/// Take away what [`draw`] did.
pub(crate) fn undraw() {
    crate::pages::card::hide();
    crate::pages::notice::uncover();
    join::set_covered(false);
}

/// Raise the cover with `lines`: the camera pulls out, then the loading screen.
pub(crate) fn raise(game: &Game, lines: [String; 2]) {
    draw(lines);
    sky::rise(game, false);
}

/// The same for a game that ends soon: the launcher does not wait for long.
pub(crate) fn raise_to_end(game: &Game, lines: [String; 2]) {
    draw(lines);
    sky::rise(game, true);
}

/// The same for a card (`crate::pages::card`), which says what there is to say. Up already, it stays.
pub(crate) fn for_a_card(game: &Game) {
    crate::pages::notice::uncover();
    join::set_covered(true);
    if !is_up(game) {
        join::set_cover(Cover::Line);
    }
    sky::rise(game, false);
}

/// Change the cover's words.
pub(crate) fn text(lines: [String; 2]) {
    crate::pages::notice::cover(lines);
}

/// Whether the world is hidden behind the loading screen.
pub(crate) fn is_up(game: &Game) -> bool {
    sky::covers(game)
}

/// Lower the cover: the loading screen goes and the camera comes down onto the player where they stand
/// now; the UI and its input are back once it is there.
pub(crate) fn lower(game: &Game) {
    if sky::runs() {
        crate::pages::card::hide();
        sky::land_here(game);
    } else {
        undraw();
    }
}

/// Lower it for the page of a resource that holds the spawn: the loading screen goes, the camera waits.
pub(crate) fn open(game: &Game) {
    if !sky::open(game) {
        lower(game);
    }
}
