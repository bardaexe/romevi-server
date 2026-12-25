// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A live stand-in moved after its player: on foot, driving its car's copy, or riding along.

use romevi_session::{DRIVER, Ride, Transform};
use serde_json::{Value, json};

use super::stand_in::{REMAKE_FRAMES, StandIn, leave_car};
use crate::game::making::{Body, step};
use crate::game::motion::{distance, put, vector, walk};
use crate::game::native;
use crate::game::{Game, entity};

/// A passenger sits in a driver's copy whose vehicle is this near its own seat.
pub(crate) const PASSENGER_REACH: f32 = 3.0;

/// A stand-in on foot that is not put where its player is yet: put there first, at this place
/// and heading (radians).
pub(super) fn opening(placed: bool, pose: &Transform) -> Option<([f32; 3], f32)> {
    (!placed).then(|| (pose.position(), pose.heading()))
}

/// Move one live stand-in after its player; on foot and `held` (an act plays), only brought along.
pub(super) fn follow(
    game: &Game,
    stand_in: &mut StandIn,
    ped: &Value,
    pose: &Transform,
    copies: &[(u128, [f32; 3])],
    starts: &mut usize,
    held: bool,
) {
    (stand_in.actual, stand_in.facing, stand_in.snapped) = (None, None, false);
    match pose.ride() {
        Some(ride) if ride.seat == DRIVER => drive(game, stand_in, ped, ride, starts),
        Some(ride) => ride_along(game, stand_in, ped, ride, copies),
        None => on_foot(game, stand_in, ped, pose, held),
    }
}

/// A stand-in whose player drives: its car's copy kept, made and driven.
fn drive(game: &Game, stand_in: &mut StandIn, ped: &Value, ride: Ride, starts: &mut usize) {
    let heading = ride.rotation[2].to_radians();
    let (model, car) = stand_in.car.get_or_insert((
        ride.model,
        Body::Loading {
            model: ride.model,
            frames: 0,
        },
    ));
    if *model != ride.model {
        if let Some(guid) = car.live() {
            game.delete(guid);
        }
        *model = ride.model;
        *car = Body::Loading {
            model: ride.model,
            frames: 0,
        };
        stand_in.seated = None;
        stand_in.car_valid = false;
    }
    // Its copy gone from the game: made again after a short rest.
    if let Some(guid) = car.live() {
        if game.valid(guid) {
            stand_in.car_valid = true;
        } else if stand_in.car_valid {
            tracing::warn!(
                "the car of a stand-in (model {:016X}) is gone from the game; making it \
                 again",
                ride.model
            );
            *car = Body::Resting(REMAKE_FRAMES);
            stand_in.seated = None;
            stand_in.car_valid = false;
        }
    }
    if matches!(car, Body::Resting(0)) {
        *car = Body::Loading {
            model: *model,
            frames: 0,
        };
    }
    step(game, car, ride.position, heading, true, starts, &|| {
        format!("car of a stand-in (model {:016X})", ride.model)
    });
    let live = car.live();
    seat_driver(game, stand_in, ped, ride, heading, live);
}

/// The driver put in its car's copy (`live`, once made) and the car put where the player's is.
fn seat_driver(
    game: &Game,
    stand_in: &mut StandIn,
    ped: &Value,
    ride: Ride,
    heading: f32,
    live: Option<u128>,
) {
    match live {
        Some(guid) => {
            let vehicle = entity(guid);
            if stand_in.seated != Some((guid, DRIVER)) {
                game.run(
                    native!("SET_ENTITY_AS_MISSION_ENTITY"),
                    &[vehicle.clone(), json!(true), json!(true)],
                );
                game.run(
                    native!("SET_PED_INTO_VEHICLE"),
                    &[ped.clone(), vehicle.clone(), json!(DRIVER)],
                );
                stand_in.seated = Some((guid, DRIVER));
            }
            put(game, &vehicle, ride.position, heading);
            game.run(
                native!("SET_ENTITY_VELOCITY"),
                &[vehicle, vector(ride.velocity)],
            );
            stand_in.told = "drive its car";
        }
        // Until its copy is made the driver stands where the vehicle is.
        None => {
            put(game, ped, ride.position, heading);
            stand_in.told = "put";
        }
    }
}

/// A stand-in whose player rides along: sat in the driver's copy near its seat.
fn ride_along(
    game: &Game,
    stand_in: &mut StandIn,
    ped: &Value,
    ride: Ride,
    copies: &[(u128, [f32; 3])],
) {
    leave_car(game, stand_in);
    let copy = copies
        .iter()
        .find(|(_, at)| distance(*at, ride.position) <= PASSENGER_REACH)
        .map(|(guid, _)| *guid);
    match copy {
        Some(guid) if stand_in.seated != Some((guid, ride.seat)) => {
            game.run(
                native!("SET_PED_INTO_VEHICLE"),
                &[ped.clone(), entity(guid), json!(ride.seat)],
            );
            stand_in.seated = Some((guid, ride.seat));
            stand_in.told = "sit in a driver's car";
        }
        Some(_) => {}
        None => {
            stand_in.seated = None;
            put(game, ped, ride.position, ride.rotation[2].to_radians());
            stand_in.told = "put";
        }
    }
}

/// A stand-in whose player is on foot: out of any car, put once, then held to its player's place;
/// its legs walk unless an act has them (then they walk at once after).
fn on_foot(game: &Game, stand_in: &mut StandIn, ped: &Value, pose: &Transform, held: bool) {
    leave_car(game, stand_in);
    if stand_in.seated.take().is_some() {
        game.run(
            native!("CLEAR_PED_TASKS_IMMEDIATELY"),
            &[ped.clone(), json!(false), json!(false)],
        );
        stand_in.tasked = None;
    }
    // Made: put where its player is once, before it is walked (a made ped lands on a
    // ground it finds, sometimes below).
    if let Some((at, heading)) = opening(stand_in.placed, pose) {
        put(game, ped, at, heading);
        stand_in.placed = true;
        stand_in.tasked = None;
    }
    let walked = walk(game, ped, &mut stand_in.tasked, pose, held);
    if held {
        stand_in.told = "act";
    }
    if let Some(told) = walked.told {
        stand_in.told = told;
    }
    (stand_in.actual, stand_in.facing) = (walked.at, walked.facing);
    stand_in.snapped = walked.snapped;
}
