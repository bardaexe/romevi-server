// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Leaving the server for another (a switch): the fires the server's orders started here are put
//! out where they burn (the table has no native that removes a script fire by its id), and the
//! claims and copies are forgotten.

use serde_json::{Value, json};

use crate::game::{Game, NamedNative, native};

use super::local::{LOCAL, SPREAD_REACH};

/// The natives that put out the fires at `fires`, each with the reach a fire spreads.
pub(super) fn put_out(fires: &[[f32; 3]]) -> Vec<(&'static NamedNative, Vec<Value>)> {
    fires
        .iter()
        .map(|at| {
            (
                native!("STOP_FIRE_IN_RANGE"),
                vec![
                    json!({"x": at[0], "y": at[1], "z": at[2]}),
                    json!(SPREAD_REACH),
                ],
            )
        })
        .collect()
}

/// Put the fires out, then forget the session's blasts.
pub(crate) fn leave(game: &Game) {
    let fires: Vec<[f32; 3]> = LOCAL
        .lock()
        .map(|local| local.fires().collect())
        .unwrap_or_default();
    for (native, args) in put_out(&fires) {
        game.run(native, &args);
    }
    super::orders::clear();
}

/// Whether a server's blast, fire, claim or projectile copy is still kept.
pub(crate) fn holds() -> bool {
    LOCAL.lock().is_ok_and(|local| local.holds())
}
