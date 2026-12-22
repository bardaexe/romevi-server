// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The entity sets of the game's interiors that resources turned on or off
//! (`Order::InteriorSet`): kept, and applied to each interior whenever this game has it loaded
//! and its set differs.
//!
//! An interior is loaded only near the player, and loading it again brings its own sets back,
//! so every [`CHECK_EVERY`] frames each kept set is compared with the game's and put right.

use std::collections::BTreeMap;
use std::sync::Mutex;

use romevi_session::Order;
use romevi_session::order::InteriorSet;
use serde_json::{Value, json};

use crate::game::{Game, native};

/// Frames between two looks at the interiors: about half a second.
const CHECK_EVERY: u32 = 30;
/// The most sets kept, as the server keeps them.
const MAX_SETS: usize = 1024;
/// Centimetres in a metre: places are kept to whole centimetres.
const CENTIMETRES: f32 = 100.0;

/// A set's key: its place in whole centimetres, and the set.
type Key = ([i32; 3], u32);

/// The kept sets by place (whole centimetres) and set, the frames since the last look, and each
/// set this game changed as the game had it before (to give back on a switch).
#[derive(Default)]
struct Interiors {
    sets: BTreeMap<Key, InteriorSet>,
    frames: u32,
    before: BTreeMap<Key, InteriorSet>,
}

static INTERIORS: Mutex<Option<Interiors>> = Mutex::new(None);

/// A place to whole centimetres, as a key; none for a place that is not one.
fn spot(at: [f32; 3]) -> Option<[i32; 3]> {
    at.iter()
        .all(|metres| metres.is_finite())
        .then(|| at.map(|metres| (metres * CENTIMETRES).round() as i32))
}

/// From the session thread: the server's entity set orders of one turn.
pub(crate) fn orders(received: &[Order]) {
    let Ok(mut guard) = INTERIORS.lock() else {
        return;
    };
    let interiors = guard.get_or_insert_with(Interiors::default);
    for order in received {
        let Order::InteriorSet(set) = order else {
            continue;
        };
        let Some(key) = spot(set.at).map(|at| (at, set.set)) else {
            continue;
        };
        if interiors.sets.contains_key(&key) || interiors.sets.len() < MAX_SETS {
            interiors.sets.insert(key, set.clone());
        }
    }
}

/// The session ended: the server's sets are void.
pub(crate) fn clear() {
    if let Ok(mut guard) = INTERIORS.lock() {
        *guard = None;
    }
}

/// Once a frame: every [`CHECK_EVERY`] frames, each kept set put right where its interior is
/// loaded.
pub(crate) fn tick(game: &Game) {
    let Ok(mut guard) = INTERIORS.lock() else {
        return;
    };
    let Some(interiors) = guard.as_mut() else {
        return;
    };
    interiors.frames += 1;
    if interiors.frames < CHECK_EVERY {
        return;
    }
    interiors.frames = 0;
    let Interiors { sets, before, .. } = interiors;
    for (key, set) in sets.iter() {
        if apply(game, set) == Applied::Changed {
            before.entry(*key).or_insert_with(|| InteriorSet {
                on: !set.on,
                ..set.clone()
            });
        }
    }
}

/// Leaving the server for another (a switch): each set this game changed is put back as the
/// game had it, where its interior is loaded; the others stay listed, and hold.
pub(crate) fn leave(game: &Game) {
    let Ok(mut guard) = INTERIORS.lock() else {
        return;
    };
    let before = guard
        .take()
        .map(|interiors| interiors.before)
        .unwrap_or_default();
    let left: BTreeMap<Key, InteriorSet> = before
        .into_iter()
        .filter(|(_, set)| apply(game, set) == Applied::NotLoaded)
        .collect();
    if !left.is_empty() {
        tracing::warn!(
            "interiors: {} set(s) changed for the server could not be given back (not loaded)",
            left.len()
        );
        *guard = Some(Interiors {
            before: left,
            ..Interiors::default()
        });
    }
}

/// Whether a set changed for a server is kept, or not given back yet.
pub(crate) fn holds() -> bool {
    INTERIORS.lock().is_ok_and(|guard| {
        guard
            .as_ref()
            .is_some_and(|interiors| !interiors.sets.is_empty() || !interiors.before.is_empty())
    })
}

/// What [`apply`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Applied {
    /// The interior is not loaded in this game.
    NotLoaded,
    /// The set already was as wanted.
    Already,
    /// The set was changed.
    Changed,
}

/// A place as the natives take a vector.
fn vector(at: [f32; 3]) -> Value {
    json!({"x": at[0], "y": at[1], "z": at[2]})
}

/// Put `set` right in its interior, when this game has it loaded.
fn apply(game: &Game, set: &InteriorSet) -> Applied {
    let Some(interior) = game
        .int(native!("GET_INTERIOR_AT_COORDS"), &[vector(set.at)])
        .filter(|interior| *interior != 0)
    else {
        return Applied::NotLoaded;
    };
    let interior = json!(interior);
    if !game.bool(
        native!("IS_VALID_INTERIOR"),
        std::slice::from_ref(&interior),
    ) || !game.bool(
        native!("IS_INTERIOR_READY"),
        std::slice::from_ref(&interior),
    ) {
        return Applied::NotLoaded;
    }
    let hash = json!(set.set);
    let on = game.bool(
        native!("IS_INTERIOR_ENTITY_SET_ACTIVE"),
        &[interior.clone(), hash.clone()],
    );
    if on == set.on {
        return Applied::Already;
    }
    if set.on {
        game.run(
            native!("ACTIVATE_INTERIOR_ENTITY_SET"),
            &[interior, hash, json!(0), json!(true)],
        );
    } else {
        game.run(
            native!("DEACTIVATE_INTERIOR_ENTITY_SET"),
            &[interior, hash, json!(true)],
        );
    }
    Applied::Changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_kept_to_the_centimetre_and_never_as_nothing() {
        assert_eq!(spot([1.004, -2.0, 30.0]), Some([100, -200, 3000]));
        assert_eq!(spot([1.006, -2.0, 30.0]), Some([101, -200, 3000]));
        assert_eq!(spot([f32::NAN, 0.0, 0.0]), None);
    }
}
