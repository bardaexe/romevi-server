// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The switch's cover: the framework's UI hidden and its input withheld (`crate::platform::join`),
//! the screen faded out under the cover's own owner (so a resource's fade cannot lift it), and
//! an opaque layer over the whole frame with the cover's words (`crate::pages::notice`). With
//! the drawing layer off only the fade covers.

use serde_json::{Value, json};

use crate::game::{Game, NamedNative, native};
use crate::platform::join;

/// The owner the cover's fade is asked and taken back under: the name hash of
/// `romevi_switch_cover`, no script's.
pub(crate) const COVER_OWNER: u32 = 0xDB6B_C32C;
/// The kind every fade of the game's own scripts asks for, as the arrival's fade
/// (`crate::world::spawn`).
const FADE_KIND: i64 = 21;
/// How long the screen takes to go black, in milliseconds.
const FADE_OUT_MS: i64 = 500;
/// How long the screen takes to come back once the new server's spawn landed, in milliseconds.
const FADE_IN_MS: i64 = 500;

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

/// The cover's words when a join from single player did not come about, and why.
pub(crate) fn back(reason: &str) -> [String; 2] {
    [reason.to_owned(), "Your story goes on".to_owned()]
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

/// The cover's words once the game is not on its server any more, and why.
pub(crate) fn dropped(reason: &str) -> [String; 2] {
    [reason.to_owned(), "Going back to single player".to_owned()]
}

/// The fade out the cover asks for.
pub(crate) fn fade_out() -> (&'static NamedNative, Vec<Value>) {
    (
        native!("_INITIATE_SCREEN_FADE_OUT"),
        vec![
            json!(COVER_OWNER),
            json!(FADE_OUT_MS),
            json!(0),
            json!(0),
            json!(0),
            json!(false),
            json!(0),
            json!(FADE_KIND),
        ],
    )
}

/// The fade taken back when the cover comes down.
pub(crate) fn fade_in() -> (&'static NamedNative, Vec<Value>) {
    (
        native!("_REVOKE_SCREEN_FADE_OUT"),
        vec![json!(COVER_OWNER), json!(FADE_IN_MS), json!(FADE_KIND)],
    )
}

/// Draw the cover with `lines` over the frame, without the game's own fade: from any thread.
pub(crate) fn draw(lines: [String; 2]) {
    join::set_covered(true);
    crate::pages::notice::cover(lines);
}

/// Take away what [`draw`] drew.
pub(crate) fn undraw() {
    crate::pages::notice::uncover();
    join::set_covered(false);
}

/// Raise the cover with `lines`.
pub(crate) fn raise(game: &Game, lines: [String; 2]) {
    draw(lines);
    let (native, args) = fade_out();
    game.run(native, &args);
}

/// Change the cover's words.
pub(crate) fn text(lines: [String; 2]) {
    crate::pages::notice::cover(lines);
}

/// Whether the screen is black under the cover.
pub(crate) fn faded(game: &Game) -> bool {
    game.bool(native!("IS_SCREEN_FADED_OUT"), &[])
}

/// Lower the cover: the fade taken back, the layer gone, the UI and its input back.
pub(crate) fn lower(game: &Game) {
    let (native, args) = fade_in();
    game.run(native, &args);
    undraw();
}
