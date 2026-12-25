// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The local player's seat: getting into a shared vehicle, or moving within it, asked; out of one
//! the server still seats them in, said; a car at the wheel proposed.

use std::time::{Duration, Instant};

use romevi_session::entity::{self, EntityId};
use romevi_session::packet::ToServer;
use romevi_session::{DRIVER, PlayerId};
use serde_json::json;

use crate::game::local::Reading;
use crate::game::native;
use crate::game::{Game, entity as handle};

use super::board;
use super::body::state;
use super::copies::{Vehicles, guid};
use super::tick::vehicles_of;

/// A seat asked for and not answered is asked again after this.
pub(super) const ASK_AGAIN: Duration = Duration::from_secs(1);

/// Out of a vehicle the server still seats the player in this long: the server is told.
pub(super) const OUT_FOR: Duration = Duration::from_millis(500);

/// The local player's seat: ask for the one the game puts them in, bring a car from traffic in,
/// and say when they are out.
pub(super) fn seat(
    game: &Game,
    vehicles: &mut Vehicles,
    me: PlayerId,
    entities: &[entity::Shared],
    reading: &Reading,
) {
    let now = Instant::now();
    let given = vehicles_of(entities).find_map(|shared| {
        shared
            .seats
            .iter()
            .find(|(_, player)| *player == me)
            .map(|(seat, _)| (shared.id, *seat))
    });
    // In a vehicle, or getting into one: which, and the seat.
    let inside = reading
        .vehicle
        .as_ref()
        .and_then(guid)
        .zip(reading.ride.map(|ride| ride.seat));
    let entering = || {
        let vehicle = game.entity(
            native!("GET_VEHICLE_PED_IS_ENTERING"),
            &[reading.ped.clone(), json!(false)],
        )?;
        let seat = game.int(
            native!("GET_SEAT_PED_IS_TRYING_TO_ENTER"),
            std::slice::from_ref(&reading.ped),
        )?;
        Some((guid(&vehicle)?, i8::try_from(seat).ok()?))
    };
    let Some((car, seat)) = inside.or_else(entering) else {
        // Out of every vehicle: the server is told, once, if it still seats the player.
        out_of_every_vehicle(vehicles, given.map(|(id, _)| id), now);
        return;
    };
    vehicles.out = None;
    let shared = vehicles
        .copies
        .iter()
        .find(|(_, copy)| copy.body.live() == Some(car))
        .map(|(id, _)| *id);
    match shared {
        Some(id) => {
            // The game's enter heading for another player's seat: a passenger seat instead.
            if inside.is_none() && beside(game, vehicles, (reading, me), entities, (id, car, seat))
            {
                return;
            }
            let asked_now = vehicles.asked.is_some_and(|(asked, at, when)| {
                (asked, at) == (id, seat) && now.saturating_duration_since(when) < ASK_AGAIN
            });
            if given != Some((id, seat)) && !asked_now {
                vehicles.outgoing.push(ToServer::Seat {
                    entity: id.get(),
                    seat,
                });
                vehicles.asked = Some((id, seat, now));
            }
        }
        // At the wheel of a car that is not shared: propose it.
        None if inside.is_some() && seat == DRIVER && !vehicles.kept.contains(&car) => {
            propose(game, vehicles, reading, car, now);
        }
        None => {}
    }
}

/// The local player getting into `seat` of shared vehicle `id` (copy `car`): true when it is
/// another player's seat, and a passenger seat is asked for instead (`board::instead`).
fn beside(
    game: &Game,
    vehicles: &mut Vehicles,
    (reading, me): (&Reading, PlayerId),
    entities: &[entity::Shared],
    (id, car, seat): (EntityId, u128, i8),
) -> bool {
    vehicles_of(entities)
        .find(|shared| shared.id == id)
        .is_some_and(|shared| {
            board::instead(
                game,
                vehicles,
                (&reading.ped, me),
                (shared, car, seat),
                Instant::now(),
            )
        })
}

/// The player out of every vehicle: the server is told, once and after [`OUT_FOR`], if it still
/// seats them in `given`. Not while the vehicle it put them in is still being made here.
fn out_of_every_vehicle(vehicles: &mut Vehicles, given: Option<EntityId>, now: Instant) {
    match given.filter(|_| vehicles.placing.is_none()) {
        Some(id) => {
            let (since, told) = vehicles.out.get_or_insert((now, false));
            if !*told && now.saturating_duration_since(*since) >= OUT_FOR {
                vehicles.outgoing.push(ToServer::Leave { entity: id.get() });
                *told = true;
            }
        }
        None => vehicles.out = None,
    }
}

/// The player at the wheel of `car`, a car not shared: proposed to the server, unless a proposal
/// is still waiting for its answer.
fn propose(game: &Game, vehicles: &mut Vehicles, reading: &Reading, car: u128, now: Instant) {
    let waiting = vehicles
        .proposal
        .is_some_and(|(.., when)| now.saturating_duration_since(when) < PROPOSE_AGAIN);
    if waiting {
        return;
    }
    let Some(ride) = reading.ride else { return };
    let vehicle = handle(car);
    let Some(state) = state(game, &vehicle, 0) else {
        return;
    };
    vehicles.references = vehicles.references.wrapping_add(1).max(1);
    let reference = vehicles.references;
    vehicles.outgoing.push(ToServer::Propose {
        reference,
        model: ride.model,
        position: state.position,
        rotation: state.rotation,
        velocity: state.velocity,
        engine: state.engine,
        body: state.body,
        flags: state.flags,
        seat: DRIVER,
    });
    vehicles.proposal = Some((reference, car, ride.model, now));
}

/// A proposal not answered is made again after this.
pub(super) const PROPOSE_AGAIN: Duration = Duration::from_secs(5);
