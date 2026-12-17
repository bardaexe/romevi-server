// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A shared door found among the game's own.

use serde_json::{Value, json};

use crate::game::motion;
use crate::game::{Game, native};

/// A door counts as opened past this share of its swing.
pub(super) const OPENED: f32 = 0.1;

/// Doors are watched for the player opening them within this.
pub(super) const DOOR_NEAR: f32 = 3.0;

/// A door's object is looked for within this of the door's position.
pub(super) const DOOR_SEARCH: f32 = 2.0;

pub(super) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

/// The game's door (its 64-bit handle) for a shared one: `model` is the door's
/// model key, and the door is the object of that model nearest `position`. A 32-bit `model` may
/// instead be the game's own hash for a door of the map (`_GET_DOOR_FROM_HASH`).
pub(super) fn door(game: &Game, model: u64, position: [f32; 3]) -> Option<Value> {
    let found = |door: Option<Vec<Value>>| {
        door?
            .into_iter()
            .next()
            .filter(|door| !door.is_null() && door.as_i64() != Some(0))
    };
    let hash = u32::try_from(model)
        .ok()
        .or_else(|| i32::try_from(model as i64).ok().map(|hash| hash as u32));
    if let Some(door) =
        hash.and_then(|hash| found(game.call(native!("_GET_DOOR_FROM_HASH"), &[json!(hash)])))
    {
        return Some(door);
    }
    let object = game.entity(
        native!("GET_CLOSEST_OBJECT_OF_TYPE"),
        &[
            motion::vector(position),
            json!(DOOR_SEARCH),
            json!(model as i64),
            json!(false),
            json!(false),
            json!(false),
        ],
    )?;
    found(game.call(native!("_GET_DOOR_FROM_ENTITY"), &[object]))
}
