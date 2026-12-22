// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A shape the server told, as the game's body controls want it.

use std::collections::BTreeMap;

use romevi_game::shape::{Shapes, Want, add};
use romevi_session::shape::Shape;

/// What `shape` asks of the game: each control's offset by the game's id, and the size. A
/// control this game does not offer is left out and logged.
pub(super) fn want_of(player: u64, shape: &Shape) -> Want {
    let mut want = Want {
        controls: BTreeMap::new(),
        size: shape.size,
    };
    for (key, offset) in &shape.controls {
        if let Err(why) = add(&mut want.controls, key, *offset) {
            tracing::warn!("shapes: player {player}: {why}; left out");
        }
    }
    want
}

/// Every player's whole shape is `shapes` now: theirs asked, and the shape of any player no
/// longer in it ended.
pub(super) fn ask_all(held: &mut Shapes<u64>, shapes: &BTreeMap<u64, Shape>) {
    for player in held.who() {
        if !shapes.contains_key(&player) {
            let _ = held.ask(player, Want::default());
        }
    }
    for (&player, shape) in shapes {
        if let Err(why) = held.ask(player, want_of(player, shape)) {
            tracing::warn!("shapes: player {player}: {why}");
        }
    }
}
