// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where the copy of a shared ped another game simulates lies, against the server's place.

use serde_json::json;

use crate::game::{Game, motion, native};

use super::tick::Shown;

/// Whether a copy another game simulates is left where it lies: limp, and not a dead one far
/// from where the server has it.
pub(super) fn lies(game: &Game, this: &Shown) -> bool {
    motion::limp(game, &this.ped) && !(this.dead && far(game, this))
}

/// Farther than this (metres) from the server's place a dead copy is put there: a resource moved it.
const LIES_FAR: f32 = 3.0;

/// Whether the copy is farther from the server's place than a body rolls.
fn far(game: &Game, this: &Shown) -> bool {
    apart(game, this).is_some_and(|metres| metres > LIES_FAR)
}

/// How far (metres) the copy is from the server's place; none when the game does not say.
pub(super) fn apart(game: &Game, this: &Shown) -> Option<f32> {
    let arguments = [this.ped.clone(), json!(true)];
    let wanted = this.shared.body.position;
    let at = game.vector(native!("GET_ENTITY_COORDS"), &arguments)?;
    let off: [f32; 3] = std::array::from_fn(|axis| at[axis] - wanted[axis]);
    Some(off[0].hypot(off[1]).hypot(off[2]))
}
