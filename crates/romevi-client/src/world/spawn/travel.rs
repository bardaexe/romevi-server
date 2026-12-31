// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's teleport carried out: a near one at once, a far one in stages ([`super::trip`]),
//! one stage a frame. The body moved is the player, or the car they drive (its riders go with
//! it); a passenger is moved alone. When the server gives a heading the body is turned to it
//! once it is placed: at once on a near teleport, as it is set down on the target on a far one.
//! A trip under way ends (the body let go where it is, its heading never given) when another
//! teleport or a spawn is ordered, when the player leaves the server's world, or when the body is
//! gone.
//!
//! `FREEZE_ENTITY_POSITION`, `SET_FOCUS_POS_AND_VEL`, `REQUEST_COLLISION_AT_COORD` and the two
//! `HAS_COLLISION_LOADED_AROUND_*` reads are the game's own, but how they behave together on a
//! far trip needs checking in the game; every stage is logged.

use std::sync::Mutex;
use std::time::Instant;

use romevi_session::DRIVER;
use serde_json::{Value, json};

use crate::game::{Game, NamedNative, native};

use super::arrival::{self, Arrival};
use super::footing::{self, Next};
use super::tick::{guid, place};
use super::trip::{self, Asks, Progress, Step, Trip};

/// The trip under way and the body it moves; a spawn's arrival carries its answer.
struct Going {
    trip: Trip,
    body: Value,
    arrival: Option<Arrival>,
}

static GOING: Mutex<Option<Going>> = Mutex::new(None);

/// A position as natives take a `Vector3`.
fn vector(position: [f32; 3]) -> Value {
    json!({"x": position[0], "y": position[1], "z": position[2]})
}

/// The native that carries `step` out on `body`, with its arguments.
pub(super) fn call(step: Step, body: &Value) -> (&'static NamedNative, Vec<Value>) {
    match step {
        Step::Freeze(on) => (
            native!("FREEZE_ENTITY_POSITION"),
            vec![body.clone(), json!(on)],
        ),
        Step::Place(position) => place(body, &position.map(f64::from)),
        Step::Focus(Some(at)) => (
            native!("SET_FOCUS_POS_AND_VEL"),
            vec![vector(at), vector([0.0; 3])],
        ),
        Step::Focus(None) => (native!("CLEAR_FOCUS"), Vec::new()),
        Step::Collision(at) => (native!("REQUEST_COLLISION_AT_COORD"), vec![vector(at)]),
        // The game's headings are radians.
        Step::Turn(heading) => (
            native!("SET_ENTITY_HEADING"),
            vec![body.clone(), json!(heading)],
        ),
    }
}

fn run(game: &Game, steps: &[Step], body: &Value) {
    for step in steps {
        let (native, args) = call(*step, body);
        game.run(native, &args);
    }
}

/// What a teleport moves: the car `ped` drives, or `ped`.
fn body(game: &Game, ped: &Value) -> Value {
    let Some(vehicle) = game.entity(
        native!("GET_VEHICLE_PED_IS_USING"),
        &[ped.clone(), json!(false)],
    ) else {
        return ped.clone();
    };
    let driver = game.entity(
        native!("GET_PED_IN_VEHICLE_SEAT"),
        &[vehicle.clone(), json!(DRIVER)],
    );
    if driver.as_ref() == Some(ped) {
        vehicle
    } else {
        ped.clone()
    }
}

/// End the trip under way, if any: the body let go where it is.
pub(super) fn end(game: &Game, why: &str) {
    let Some(going) = GOING.lock().ok().and_then(|mut going| going.take()) else {
        return;
    };
    tracing::info!("teleport: the trip under way ends ({why}); let go where it is");
    crate::world::sky::stopped();
    run(game, &trip::release(), &going.body);
    if let Some(arrival) = going.arrival {
        arrival::ended(game, arrival);
    }
}

/// A spawn's arrival: `ped` held and put at `to`, landed once the ground around it is loaded
/// ([`Trip::arrive`]); its answer goes then. The caller ended any trip under way.
pub(super) fn arrive(game: &Game, ped: &Value, to: [f64; 3], arrival: Arrival) {
    super::parked::let_go(game);
    let (trip, steps) = Trip::arrive(to.map(|value| value as f32), Instant::now());
    run(game, &steps, ped);
    arrival::begun();
    tracing::info!(
        "spawn: placed at the spawn the server chose, held until the ground is loaded{}",
        if arrival.fade { " (under a fade)" } else { "" }
    );
    if let Ok(mut going) = GOING.lock() {
        *going = Some(Going {
            trip,
            body: ped.clone(),
            arrival: Some(arrival),
        });
    }
}

/// Where `body` is now; none when the game does not say.
pub(super) fn whereabouts(game: &Game, body: &Value) -> Option<[f32; 3]> {
    game.vector(native!("GET_ENTITY_COORDS"), &[body.clone(), json!(false)])
}

/// Which way `ped` looks, in radians; north when the game does not say.
fn heading(game: &Game, ped: &Value) -> f32 {
    game.float(native!("GET_ENTITY_HEADING"), std::slice::from_ref(ped))
        .unwrap_or(0.0)
}

/// Carry out a teleport of `ped` to `position`, turned to `turned` (radians) when the server gave
/// a heading: at once when it is near, else the trip starts and turns it as it sets it down.
pub(super) fn start(
    game: &Game,
    ped: &Value,
    position: [f64; 3],
    turned: Option<f64>,
) -> Result<(), String> {
    end(game, "another teleport");
    super::parked::let_go(game);
    let turned = turned.map(|heading| heading as f32);
    let facing = turned.unwrap_or_else(|| heading(game, ped));
    crate::world::sky::aim(position.map(|value| value as f32), facing);
    let body = body(game, ped);
    let to = position.map(|value| value as f32);
    let Some(from) = whereabouts(game, &body).filter(|from| trip::far(*from, to)) else {
        crate::world::sky::landed();
        // Turned only once it is placed.
        let placed = trip::near(to, turned).into_iter().all(|step| {
            let (native, args) = call(step, &body);
            game.run(native, &args)
        });
        return placed
            .then_some(())
            .ok_or_else(|| "the player could not be placed".to_owned());
    };
    let (trip, steps) = Trip::start(from, to, turned, Instant::now());
    run(game, &steps, &body);
    tracing::info!(
        "teleport: a far trip, up to {:.0} m and across to the target",
        trip.height
    );
    if let Ok(mut going) = GOING.lock() {
        *going = Some(Going {
            trip,
            body,
            arrival: None,
        });
    }
    Ok(())
}

/// What the game says the trip asks.
fn reading(game: &Game, going: &Going) -> bool {
    match going.trip.asks() {
        Asks::Nothing => false,
        Asks::Target => game.bool(
            native!("HAS_COLLISION_LOADED_AROUND_POSITION"),
            &[vector(going.trip.to)],
        ),
        Asks::Body => game.bool(
            native!("HAS_COLLISION_LOADED_AROUND_ENTITY"),
            std::slice::from_ref(&going.body),
        ),
    }
}

/// The log's line for a trip's progress; none while it only goes on.
pub(super) fn line(progress: Progress) -> Option<&'static str> {
    match progress {
        Progress::Going => None,
        Progress::Down { loaded: true } => Some("teleport: the target's ground is loaded; down"),
        Progress::Down { loaded: false } => {
            Some("teleport: the target's ground did not read as loaded in time; down all the same")
        }
        Progress::Landed { loaded: true } => Some("teleport: landed on loaded ground; let go"),
        Progress::Landed { loaded: false } => {
            Some("teleport: the ground around the player did not read as loaded in time; let go")
        }
    }
}

/// Whether the body of `going`, held at its place with the ground there loaded, may be let go. When the
/// player came back in mid-air it goes down first, held: a new trip to there begins ([`footing`]).
fn has_footing(game: &Game, going: &mut Going) -> bool {
    let Some(arrival) = going.arrival.as_mut() else {
        return true;
    };
    let Some(search) = arrival.footing.as_mut() else {
        return true;
    };
    let under = footing::under(game, &going.body, search.place());
    let to = match search.next(under) {
        Next::Stay => return true,
        Next::GiveUp => {
            tracing::warn!("spawn: nothing was found under the place the player came back to");
            return true;
        }
        Next::Go(to) => to,
    };
    tracing::info!(
        "spawn: the player came back in mid-air ({under:?}); down to {:.1} m",
        to[2]
    );
    crate::world::sky::aim(to, arrival.heading);
    let (trip, steps) = Trip::arrive(to, Instant::now());
    going.trip = trip;
    run(game, &steps, &going.body);
    false
}

/// Whether a trip is under way.
pub(super) fn going() -> bool {
    GOING.lock().is_ok_and(|going| going.is_some())
}

/// Once a frame: the trip under way, one step on.
pub(super) fn tick(game: &Game, in_world: bool) {
    let Ok(mut held) = GOING.lock() else {
        return;
    };
    let Some(mut going) = held.take() else {
        return;
    };
    drop(held);
    if !in_world {
        tracing::info!("teleport: out of the server's world during a trip; let go");
        crate::world::sky::stopped();
        run(game, &trip::release(), &going.body);
        if let Some(arrival) = going.arrival {
            arrival::ended(game, arrival);
        }
        return;
    }
    let alive = guid(&going.body).is_some_and(|guid| game.valid(guid));
    if !alive {
        tracing::info!("teleport: the body of the trip is gone; the trip ends");
        crate::world::sky::stopped();
        game.run(native!("CLEAR_FOCUS"), &[]);
        if let Some(arrival) = going.arrival {
            arrival::ended(game, arrival);
        }
        return;
    }
    let loaded = reading(game, &going);
    let (steps, progress) = going.trip.step(Instant::now(), loaded);
    let landed = matches!(progress, Progress::Landed { .. });
    // Found further down, the body stays held and goes there first.
    let ends = landed && has_footing(game, &mut going);
    if ends || !landed {
        run(game, &steps, &going.body);
        if let Some(line) = line(progress) {
            tracing::info!("{line}");
        }
    }
    if !ends {
        if let Ok(mut held) = GOING.lock() {
            *held = Some(going);
        }
    } else {
        crate::world::sky::landed();
        if let Some(arrival) = going.arrival {
            arrival::ended(game, arrival);
        }
    }
}
