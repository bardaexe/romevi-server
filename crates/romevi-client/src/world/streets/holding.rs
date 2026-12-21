// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What holds on to a street car that is to go, just before it would be deleted (`super::leaving`):
//! its kind, what it hangs on and what hangs on it, and the people near it, the player included.
//! Everything is read from the census and with natives; a failed read is left unread.

use romevi_game::pools;
use serde_json::{Value, json};

use crate::game::{Game, native};

use super::ghosts::{Around, LOOK_AROUND, anyone_boarding};
use super::state::{distance, guid, handle_value};
use super::tick::Census;

/// What holds on to car `found` (value `value`) now; `player` is where the player stands.
pub(super) fn around(
    game: &Game,
    census: &Census,
    (found, value): (&pools::Found, u128),
    player: [f32; 3],
) -> Around {
    let entity = handle_value(value);
    let people = people_near(game, census, found.position, player);
    Around {
        car: is_a_car(game, &entity),
        attached: attached_to(game, &entity).map(|parent| parent.is_some()),
        towing: towing(game, census, found, value),
        boarding: people.as_ref().and_then(|(_, boarding)| *boarding),
        nearest_person: people.map(|(nearest, _)| nearest),
    }
}

/// Whether the entity's model is a plain car (`IS_THIS_MODEL_A_CAR`).
fn is_a_car(game: &Game, entity: &Value) -> Option<bool> {
    let model = game.int(native!("GET_ENTITY_MODEL"), std::slice::from_ref(entity))?;
    if model == 0 {
        return None;
    }
    first_bool(game.call(native!("IS_THIS_MODEL_A_CAR"), &[json!(model)])?)
}

/// What the entity hangs on (`GET_ENTITY_ATTACHED_TO`): `Some(None)` for nothing, `None` when the
/// read failed.
fn attached_to(game: &Game, entity: &Value) -> Option<Option<u128>> {
    let results = game.call(
        native!("GET_ENTITY_ATTACHED_TO"),
        std::slice::from_ref(entity),
    )?;
    Some(results.first().and_then(guid))
}

/// Whether another vehicle within [`LOOK_AROUND`] hangs on car `found` (value `value`); any one
/// unread leaves it unread.
fn towing(game: &Game, census: &Census, found: &pools::Found, value: u128) -> Option<bool> {
    let mut towing = false;
    for other in &census.vehicles.found {
        if other.handle == found.handle || distance(other.position, found.position) > LOOK_AROUND {
            continue;
        }
        let other_value = entity_value(game, other, pools::VEHICLE)?;
        towing |= attached_to(game, &handle_value(other_value))? == Some(value);
    }
    Some(towing)
}

/// The people within [`LOOK_AROUND`] of `at`, the player (standing at `player`) included: how
/// near the nearest is, and whether anyone is getting into a vehicle (each person's
/// `IS_PED_GETTING_INTO_A_VEHICLE`, [`anyone_boarding`]). `None` when a place is not a number.
fn people_near(
    game: &Game,
    census: &Census,
    at: [f32; 3],
    player: [f32; 3],
) -> Option<(f32, Option<bool>)> {
    let mut nearest = distance(player, at);
    let mut reads = Vec::new();
    for person in &census.peds.found {
        let away = distance(person.position, at);
        if away > LOOK_AROUND {
            continue;
        }
        nearest = nearest.min(away);
        reads.push(entity_value(game, person, pools::PED).and_then(|value| {
            first_bool(game.call(
                native!("IS_PED_GETTING_INTO_A_VEHICLE"),
                &[handle_value(value)],
            )?)
        }));
    }
    nearest
        .is_finite()
        .then(|| (nearest, anyone_boarding(reads)))
}

/// The script value of an entity the census found this frame.
fn entity_value(game: &Game, found: &pools::Found, kind: u8) -> Option<u128> {
    // SAFETY: from the features' tick, inside the framework's script scope on the game's main
    // thread; `found` is live (this census found it).
    unsafe { romevi_game::hooks::entity_value(game.image(), found.address, kind) }
}

/// A native's first result as a boolean; `None` when it gave none.
fn first_bool(results: Vec<Value>) -> Option<bool> {
    results.first()?.as_bool()
}
