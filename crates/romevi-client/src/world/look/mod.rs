// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Looks in this game: the server's orders to make the player a look (`look`, [`own`]) and to
//! show a preview person (`lookPreview`, [`preview`]), each answered with `look.made` once done
//! or given up. A look is a model and its pieces (`romevi_session::Look`); its styles are brought
//! in and fitted to the body (`crate::game::every_style`), then its pieces go on through the
//! dresser (`crate::game::dress`). Every step logs to `framework.log` with the prefix
//! `look:`, so one log tells what happened. Other players' looks are `world::others`'.

mod change;
mod leftovers;
mod moment;
mod orders;
mod own;
mod own_change;
mod preview;
mod sitter;
pub(crate) mod successor;
mod vitals;
pub(crate) mod worn;

#[cfg(test)]
mod own_change_tests;
#[cfg(test)]
mod tests;

pub(crate) use orders::{clear, orders, requests};
pub(crate) use own::{body_changes, busy, current};
pub(crate) use sitter::Sitter;

use std::time::Instant;

use romevi_game::outfit::Source;

use crate::game::{Game, dress, every_style, height};
use orders::Wanted;

/// Once a frame, on the main thread: the player's own look, the preview person, the people made to take
/// somebody's place (`successor`), the people given up on (`leftovers`), the styles brought in and fitted, then the
/// dresser's one step and the heights.
pub(crate) fn tick(game: &Game, in_world: bool) {
    let now = Instant::now();
    own::tick(game, in_world, now);
    preview::tick(game, in_world, now);
    successor::tick(game, now);
    leftovers::tick(game, now);
    every_style::step(game);
    dress::step(game);
    height::step(game);
}

/// Leaving the server for another (a switch): the player is the story character again, the
/// preview people go, the styles brought in are given back and the dresser's work dropped,
/// then the orders are forgotten.
pub(crate) fn leave(game: &Game) {
    let now = Instant::now();
    own::leave(game, now);
    preview::tick(game, false, now);
    successor::leave(game, now);
    every_style::clear();
    every_style::step(game);
    dress::clear();
    height::clear();
    orders::clear();
}

/// Whether anything of a server's looks is still in the game: the player's made person, a
/// preview, or a style brought into the game's store.
pub(crate) fn holds() -> bool {
    own::holds()
        || preview::holds()
        || successor::holds()
        || !romevi_game::every_style::store::people().is_empty()
}

/// Once a frame while the world is put back: the people given up on are followed until gone.
pub(crate) fn give_back(game: &Game) {
    leftovers::tick(game, Instant::now());
}

/// Whether a person given up on is still followed.
pub(crate) fn giving_back() -> bool {
    leftovers::any()
}

/// Dress `ped` in `wanted`'s pieces, in their colours.
fn dress_in(ped: u128, wanted: &Wanted, source: Source) {
    every_style::dress(ped, wanted.model, &wanted.pieces, source);
    dress::colour(ped, &wanted.variants);
}
