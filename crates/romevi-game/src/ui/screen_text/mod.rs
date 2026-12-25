// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors: RoxiiCz.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 132 (commit
// 8b98c837, "Draw screen text in the game's own fonts"): `mods/sixm/src/game_font.rs` and
// `mods/sixm/src/screen_text.rs`. Changed by the ROME VI contributors, 2026: split into a file a
// step, as each file's header says; the texts' options are read by the framework, and the
// framework draws the sprites this works out.

//! Text on the screen in the game's own fonts, for resources' in-game code. The game has no
//! native that draws text at a point of the screen, so its own fonts are read while it starts
//! ([`archive`]: a hook on the factory of its archive objects sees its font library open, and the
//! movie in it is read by its place in the archive), the movie's `DefineFont3` outlines are
//! parsed ([`movie`], [`font3`], [`shape`]) and drawn into a few pages ([`atlas`], [`raster`]),
//! the pages go into the game's picture store ([`store`]), and every frame each letter is a sprite
//! ([`layout`], [`sprites`]), which the framework draws with the game's sprite native. A
//! resource's texts are kept by name ([`texts`]).
//!
//! Every address is compared with its bytes first ([`code`]); on another build, or any
//! difference, the hook stays out and text is off, and the log says why.
//!
//! FasterMP has the recipe for reading the font library from VISE (github.com/letilav0/VISE,
//! Copyright (c) 2026 letilav0, MIT): `docs/ui/pictures.md` and `core/src/game_ui.cpp`, ideas
//! only; the root `NOTICE.md` holds the notices.

pub mod archive;
pub mod atlas;
mod bits;
pub mod code;
pub mod font3;
pub mod layout;
pub mod movie;
pub mod raster;
pub mod shape;
pub mod sprites;
pub mod store;
pub mod texts;

#[cfg(test)]
mod layout_tests;
#[cfg(test)]
mod movie_tests;
#[cfg(test)]
mod texts_tests;

pub use archive::{atlas as fonts, install};
pub use atlas::{Atlas, FACES, Face, Glyph};
pub use layout::{Align, Quad, Text};
pub use sprites::{MOST_SPRITES, Plan, Sprite};
pub use texts::{MOST_CHARACTERS, MOST_NAME, MOST_TEXTS, Texts};

/// Whether text can be drawn in this game: the fonts are drawn or may still come, and the store
/// did not refuse their pages.
pub fn possible() -> bool {
    archive::possible() && !store::refused()
}

/// One line on the fonts and their pages, for the log.
pub fn status() -> String {
    format!("{}; {}", archive::status(), store::status())
}

/// The face named `name` ([`FACES`]), as a text keeps it.
pub fn face_name(name: &str) -> Option<&'static str> {
    FACES
        .iter()
        .map(|(face, _)| *face)
        .find(|face| *face == name)
}
