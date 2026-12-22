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
mod orders;
mod own;
mod preview;
mod vitals;

#[cfg(test)]
mod tests;

pub(crate) use orders::{clear, orders, requests};
pub(crate) use own::{body_changes, busy};

use std::time::Instant;

use romevi_game::outfit::Source;

use crate::game::{Game, dress, every_style};
use orders::Wanted;

/// Once a frame, on the main thread: the player's own look, the preview person, the people given
/// up on (`leftovers`), the styles brought in and fitted, then the dresser's one step.
pub(crate) fn tick(game: &Game, in_world: bool) {
    let now = Instant::now();
    own::tick(game, in_world, now);
    preview::tick(game, in_world, now);
    leftovers::tick(game, now);
    every_style::step(game);
    dress::step(game);
}

/// Dress `ped` in `wanted`'s pieces, in their colours.
fn dress_in(ped: u128, wanted: &Wanted, source: Source) {
    every_style::dress(ped, wanted.model, &wanted.pieces, source);
    dress::colour(ped, &wanted.variants);
}
