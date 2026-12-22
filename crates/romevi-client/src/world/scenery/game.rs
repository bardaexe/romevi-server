// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The scenery of this game, through its natives.

use serde_json::{Value, json};

use super::kept::Scenery;
use crate::game::{Game, native};

/// The model hide's sphere around the object's place, in metres: the object's origin and no
/// neighbour of the same model.
const HIDE_RADIUS: f32 = 0.15;
/// How far a loose object may be from the place it is named by, in metres: places are kept to
/// whole centimetres.
const TOLERANCE: f32 = 0.02;

/// A loose object hidden, and what it had before.
#[derive(Debug)]
pub(super) struct Original {
    object: Value,
    frozen: bool,
    solid: bool,
}

/// The scenery of this game, through its natives.
pub(super) struct InGame<'a>(pub(super) &'a Game<'a>);

/// A place as the natives take a vector.
fn vector(at: [f32; 3]) -> Value {
    json!({"x": at[0], "y": at[1], "z": at[2]})
}

/// The model hide's arguments for `model` at `at`.
fn sphere(model: u64, at: [f32; 3]) -> [Value; 4] {
    [
        vector(at),
        json!(HIDE_RADIUS),
        json!(model as i64),
        json!(false),
    ]
}

impl Scenery for InGame<'_> {
    type Hidden = Original;

    fn hide_model(&self, model: u64, at: [f32; 3]) {
        let args = sphere(model, at);
        self.0
            .run(native!("CREATE_MODEL_HIDE_EXCLUDING_SCRIPT_OBJECTS"), &args);
    }

    fn unhide_model(&self, model: u64, at: [f32; 3]) {
        self.0.run(native!("REMOVE_MODEL_HIDE"), &sphere(model, at));
    }

    fn hide_object(&self, model: u64, at: [f32; 3]) -> Option<Original> {
        let game = self.0;
        let object = game.entity(
            native!("GET_CLOSEST_OBJECT_OF_TYPE"),
            &[
                vector(at),
                json!(HIDE_RADIUS),
                json!(model as i64),
                json!(false),
                json!(false),
                json!(false),
            ],
        )?;
        let one = std::slice::from_ref(&object);
        // One a script made, one something holds, or one hidden already is not scenery to take.
        if !is_at(game, &object, model, at)
            || game.bool(native!("IS_ENTITY_A_MISSION_ENTITY"), one)
            || game.bool(native!("IS_ENTITY_ATTACHED"), one)
            || !game.bool(native!("IS_ENTITY_VISIBLE"), one)
        {
            return None;
        }
        let frozen = game.bool(native!("_IS_ENTITY_FROZEN"), one);
        let solid = !game.bool(native!("GET_ENTITY_COLLISION_DISABLED"), one);
        let original = Original {
            object,
            frozen,
            solid,
        };
        set(game, &original.object, false, true, false);
        Some(original)
    }

    fn still(&self, model: u64, at: [f32; 3], hidden: &Original) -> bool {
        is_at(self.0, &hidden.object, model, at)
    }

    fn restore(&self, hidden: &Original) {
        set(self.0, &hidden.object, hidden.solid, hidden.frozen, true);
    }
}

/// Whether `object` is a live object of `model` at `at`: a handle kept from an earlier frame may
/// be another object's by now.
fn is_at(game: &Game, object: &Value, model: u64, at: [f32; 3]) -> bool {
    let guid = object
        .as_str()
        .and_then(|guid| u128::from_str_radix(guid, 16).ok());
    if !guid.is_some_and(|guid| game.valid(guid)) {
        return false;
    }
    let one = std::slice::from_ref(object);
    let place = game.vector(
        native!("GET_ENTITY_COORDS"),
        &[object.clone(), json!(false)],
    );
    game.int(native!("GET_ENTITY_MODEL"), one)
        .map(|key| key as u64)
        == Some(model)
        && place.is_some_and(|place| {
            (0..3)
                .map(|i| (place[i] - at[i]).powi(2))
                .sum::<f32>()
                .sqrt()
                <= TOLERANCE
        })
}

/// Freeze `object` or not (first, so a loose object without collision does not fall), make it
/// solid or not, then shown or not.
fn set(game: &Game, object: &Value, solid: bool, frozen: bool, shown: bool) {
    game.run(
        native!("FREEZE_ENTITY_POSITION"),
        &[object.clone(), json!(frozen)],
    );
    game.run(
        native!("SET_ENTITY_COLLISION"),
        &[object.clone(), json!(solid), json!(solid), json!(true)],
    );
    game.run(
        native!("SET_ENTITY_VISIBLE"),
        &[object.clone(), json!(shown)],
    );
}
