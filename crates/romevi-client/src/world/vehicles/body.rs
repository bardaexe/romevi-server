// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A vehicle's state as the game has it, and a copy put where the views have it, taken up or
//! wrecked.

use romevi_session::entity::{Body as State, EntityId, Take, status, take};
use romevi_session::inputs::Inputs;
use serde_json::{Value, json};

use crate::game::native;
use crate::game::{Game, angles, motion, take_up};
use crate::platform::telemetry::{self, Entity, Record};

use super::doors_there::SIX_DOORS;
use super::shown::doors_to_write;
use super::{controls, lights};

/// A vehicle's state as the game has it. `known` is what the server has: a wreck stays one, and
/// a parked car stays parked while nobody drives it, its engine is off and it is at rest. Its
/// doors are read among the six every car has ([`SIX_DOORS`]): a car with no copy.
pub(crate) fn state(game: &Game, vehicle: &Value, known: u16) -> Option<State> {
    copy_state(game, vehicle, known, SIX_DOORS)
}

/// [`state`] of a copy, whose doors are read among those it has (`there`,
/// [`super::doors_there`]).
pub(super) fn copy_state(game: &Game, vehicle: &Value, known: u16, there: u32) -> Option<State> {
    let position = game.vector(
        native!("GET_ENTITY_COORDS"),
        &[vehicle.clone(), json!(true)],
    )?;
    let rotation = angles::rotation(game, vehicle).unwrap_or_default();
    let velocity = game
        .vector(
            native!("GET_ENTITY_SPEED_VECTOR"),
            &[vehicle.clone(), json!(false)],
        )
        .unwrap_or_default();
    let engine = game
        .float(
            native!("GET_VEHICLE_ENGINE_HEALTH"),
            std::slice::from_ref(vehicle),
        )
        .unwrap_or(FULL_HEALTH)
        .clamp(ENGINE_DESTROYED, FULL_HEALTH);
    let body = game
        .float(
            native!("GET_VEHICLE_BODY_HEALTH"),
            std::slice::from_ref(vehicle),
        )
        .unwrap_or(FULL_HEALTH)
        .clamp(0.0, FULL_HEALTH);
    let mut flags = known & status::DESTROYED;
    if game.bool(
        native!("GET_IS_VEHICLE_ENGINE_RUNNING"),
        std::slice::from_ref(vehicle),
    ) {
        flags |= status::ENGINE;
    }
    flags |= siren(game, vehicle);
    if engine <= ENGINE_DESTROYED {
        flags |= status::DESTROYED;
    }
    let (shown, inputs) = driven(game, vehicle, flags & status::ENGINE != 0, known);
    flags |= shown;
    // Its doors, driven or not: a player opens one of a parked car, and a resource does.
    let doors = lights::doors(game, vehicle, there);
    if known & status::PARKED != 0 && parked(game, vehicle, flags, velocity) {
        flags |= status::PARKED;
    }
    let state = State {
        position,
        rotation,
        velocity,
        engine,
        body,
        flags,
        doors,
        inputs,
    };
    state.valid().then_some(state)
}

/// A car's siren as [`status`] flags: on, and muted when its lights are on and its sound is not.
fn siren(game: &Game, vehicle: &Value) -> u16 {
    if !game.bool(
        native!("IS_VEHICLE_SIREN_ON"),
        std::slice::from_ref(vehicle),
    ) {
        return 0;
    }
    if game.bool(
        native!("IS_VEHICLE_SIREN_AUDIO_ON"),
        std::slice::from_ref(vehicle),
    ) {
        status::SIREN
    } else {
        status::SIREN | status::SIREN_MUTED
    }
}

/// What a car shows (its [`status::SHOWN`] flags) and its driver's controls. With nobody at the
/// wheel it has no controls, brake lights or horn, and its lamps are read only while
/// [`lights::empty_car_is_read`] says so (`engine_runs`, and the server's flags, `known`).
fn driven(game: &Game, vehicle: &Value, engine_runs: bool, known: u16) -> (u16, Inputs) {
    match game.entity(
        native!("GET_PED_IN_VEHICLE_SEAT"),
        &[vehicle.clone(), json!(romevi_session::DRIVER)],
    ) {
        Some(driver) => (
            lights::read(game, vehicle, &driver),
            controls::read(game, vehicle),
        ),
        None if lights::empty_car_is_read(engine_runs, known) => {
            (lights::lamps(game, vehicle), Inputs::default())
        }
        None => (0, Inputs::default()),
    }
}

/// The most a parked car moves, in metres a second.
pub(super) const AT_REST: f32 = 0.5;

/// A vehicle's full engine and body health, and the engine health at which it is destroyed.
const FULL_HEALTH: f32 = 1000.0;
const ENGINE_DESTROYED: f32 = -4000.0;

/// Whether a car is parked: its engine off (`flags` as read), at rest, and nobody at the wheel.
pub(crate) fn parked(game: &Game, vehicle: &Value, flags: u16, velocity: [f32; 3]) -> bool {
    flags & status::ENGINE == 0
        && velocity.iter().map(|v| v * v).sum::<f32>().sqrt() < AT_REST
        && game
            .entity(
                native!("GET_PED_IN_VEHICLE_SEAT"),
                &[vehicle.clone(), json!(romevi_session::DRIVER)],
            )
            .is_none()
}

/// Put a copy where the server has it.
pub(super) fn place(game: &Game, vehicle: &Value, state: &State) {
    motion::put(game, vehicle, state.position, state.heading().to_radians());
    game.run(
        native!("SET_ENTITY_VELOCITY"),
        &[vehicle.clone(), motion::vector(state.velocity)],
    );
}

/// Let go of a copy that waited for this game, held in place: a held car takes no speed up.
pub(super) fn let_go(game: &Game, vehicle: &Value) {
    game.run(
        native!("FREEZE_ENTITY_POSITION"),
        &[vehicle.clone(), json!(false)],
    );
}

/// Take up the parts of the server's state `take` names, and only those: the rest of the car
/// goes on as this game drives it, and of its doors only those it has (`there`). The doors it
/// opened or shut, which are still swinging.
pub(super) fn take_up(
    game: &Game,
    vehicle: &Value,
    (state, take): (&State, Take),
    there: u32,
) -> u32 {
    take_up::place(game, vehicle, state, take);
    if take.has(take::ENGINE_HEALTH) {
        game.run(
            native!("SET_VEHICLE_ENGINE_HEALTH"),
            &[vehicle.clone(), json!(state.engine)],
        );
    }
    if take.has(take::BODY_HEALTH) {
        game.run(
            native!("SET_VEHICLE_BODY_HEALTH"),
            &[vehicle.clone(), json!(state.body)],
        );
    }
    if take.has(take::ENGINE) {
        let on = state.flags & status::ENGINE != 0;
        game.run(
            native!("SET_VEHICLE_ENGINE_ON"),
            &[vehicle.clone(), json!(on), json!(true), json!(!on)],
        );
    }
    let doors = doors_to_write(
        lights::doors(game, vehicle, there),
        state.doors,
        take.doors & there,
    );
    doors & !lights::open_doors(game, vehicle, state.doors, doors)
}

/// A vehicle the server made (a resource's, for a player) is a player's own car to the game, never
/// a stolen one: with the game's own police on (`police on`), driving it brings no wanted level.
/// Run when a copy is made and when its simulator changes. A car of the streets
/// is left to the game, in the game that brought it in and in every other.
pub(super) fn owned(game: &Game, vehicle: &Value) {
    game.run(
        native!("SET_VEHICLE_HAS_BEEN_OWNED_BY_PLAYER"),
        &[vehicle.clone(), json!(true)],
    );
    game.run(
        native!("SET_VEHICLE_IS_STOLEN"),
        &[vehicle.clone(), json!(false)],
    );
}

/// A copy of a vehicle the server has as a wreck is wrecked here too, by an explosion neither
/// seen nor heard (what is seen and heard of it came as the explosion's own order), run as an
/// order so no one claims it. Only with the hooks, which withhold its blast from the local
/// player; without them the copy stays as it was.
pub(super) fn wreck(game: &Game, vehicle: &Value) {
    if !romevi_game::hooks::installed() {
        return;
    }
    romevi_game::hooks::ordered(|| {
        game.run(
            native!("SET_ENTITY_INVINCIBLE"),
            &[vehicle.clone(), json!(false)],
        );
        game.run(
            native!("EXPLODE_VEHICLE"),
            &[vehicle.clone(), json!(false), json!(true)],
        );
    });
}

pub(super) fn record(decision: u16, id: EntityId, value: f32, code: u32) {
    telemetry::record(Record::Decision {
        decision,
        entity: Entity::Vehicle(id.get()),
        weapon: 0,
        value,
        code,
    });
}
