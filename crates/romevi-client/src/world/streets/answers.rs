// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's answers carried out, street drivers given their drive, and the player dealing
//! with the streets' own recorded.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use romevi_session::entity::{self, EntityId, Kind, status};
use romevi_session::{DRIVER, PlayerId};
use serde_json::json;

use crate::game::local::Reading;
use crate::game::native;
use crate::game::{Game, entity as handle};
use crate::platform::telemetry::{self, Entity, Record, act, decision};
use crate::world::registry;

use super::cover::{Clearing, Lane, hold};
use super::cyclists::{is_bicycle, ride_or_walk, walk_on};
use super::deletions::{delete, deletes, waits_for_copy};
use super::leaving::{Leaving, leave};
use super::pace::cruise_at_handover;
use super::state::{Proposed, Streets, guid};
use super::tick::LISTED_WITHIN;

/// A proposal never answered is let be after this many times [`LISTED_WITHIN`].
const UNANSWERED_FOR: u32 = 5;

/// `TASK_VEHICLE_DRIVE_WANDER`'s ordinary speed (metres a second: a car that was slow or stood
/// when this game got it, and one slow for a while since, `super::pace`) and driving style (the
/// game's ordinary careful driving, 786603).
pub(super) const WANDER_SPEED: f32 = 12.0;

pub(super) const WANDER_STYLE: u32 = 786_603;

/// What the server answered.
pub(super) fn answered(
    game: &Game,
    streets: &mut Streets,
    accepted: &[(u32, EntityId)],
    refused: &[(u32, u32)],
    now: Instant,
) {
    if !accepted.is_empty() {
        telemetry::record(Record::Decision {
            decision: decision::STREET_ACCEPTED,
            entity: Entity::None,
            weapon: 0,
            value: accepted.len() as f32,
            code: 0,
        });
    }
    for (reference, id) in accepted {
        if let Some(own) = streets.proposed.remove(reference) {
            streets.accepted.push((*id, Proposed { since: now, ..own }));
        }
    }
    let mut taken: Vec<(u32, Proposed, u32)> = Vec::new();
    for (reference, code) in refused {
        telemetry::record(Record::Decision {
            decision: decision::STREET_REFUSED,
            entity: Entity::None,
            weapon: 0,
            value: 1.0,
            code: *code,
        });
        if let Some(own) = streets.proposed.remove(reference) {
            taken.push((*reference, own, *code));
        }
    }
    // Cars before the people in them, who go with their car.
    taken.sort_by_key(|(_, own, _)| own.car.is_some());
    let mut cars = BTreeMap::new();
    for (reference, own, code) in taken {
        refused_one(game, streets, &mut cars, (reference, own, code), now);
    }
    // Proposals never answered are let be.
    streets
        .proposed
        .retain(|_, own| now.saturating_duration_since(own.since) < LISTED_WITHIN * UNANSWERED_FOR);
}

/// One refused: a resource's refusal goes as soon as nothing holds on to it (the server's owner
/// does not want it; a car is queued, `super::leaving`, someone in it goes with it); a double,
/// another game's cell or the street full waits for the shared ones to stand for it
/// (`super::cover`), someone in a car with their car; any other stays this game's own. `cars`
/// are the cars of the answer that wait or are queued, by reference, with their pool handles.
fn refused_one(
    game: &Game,
    streets: &mut Streets,
    cars: &mut BTreeMap<u32, u32>,
    refusal: (u32, Proposed, u32),
    now: Instant,
) {
    let (reference, own, code) = refusal;
    if !deletes(code) {
        streets.own.insert(own.handle, now);
    } else if !waits_for_copy(code) {
        refused_by_resource(game, streets, cars, (reference, own), now);
    } else if let Some(car) = own.car {
        // With its car, when the car waits too; otherwise it stays (out of a car it would leave
        // a car that drives itself).
        let held = cars
            .get(&car)
            .and_then(|handle| streets.clearing.get_mut(handle));
        match held {
            Some(clearing) => clearing.riders.push((own.handle, own.guid)),
            None => {
                streets.own.insert(own.handle, now);
            }
        }
    } else {
        let lane = Lane::of(own.kind, if own.parked { status::PARKED } else { 0 });
        let clearing = Clearing {
            guid: own.guid,
            lane,
            since: now,
            riders: Vec::new(),
            refused: true,
        };
        hold(streets, own.handle, clearing);
        if own.kind == Kind::Vehicle {
            cars.insert(reference, own.handle);
        }
    }
}

/// One a resource refused: a car queued to go (`super::leaving`), someone in a queued car with
/// it, anyone else deleted at once.
fn refused_by_resource(
    game: &Game,
    streets: &mut Streets,
    cars: &mut BTreeMap<u32, u32>,
    (reference, own): (u32, Proposed),
    now: Instant,
) {
    if own.kind == Kind::Vehicle {
        leave(
            streets,
            own.handle,
            Leaving::new(own.guid, Kind::Vehicle, now),
        );
        cars.insert(reference, own.handle);
        return;
    }
    let queued = own
        .car
        .and_then(|car| cars.get(&car))
        .and_then(|handle| streets.leaving.get_mut(handle));
    match queued {
        Some(leaving) => leaving.riders.push((own.handle, own.guid)),
        None => delete(game, streets, own.handle, own.guid, now),
    }
}

/// The street drivers this game simulates drive about: told once a generation, once the driver is made
/// and in the car (told before, the game forgets it, and the car would stand there), at about the
/// speed the car had (`super::pace`); one told a fast road's speed and slow since is told the ordinary
/// speed again. A cyclist rides on by themselves, or gets off when another game had them
/// (`super::cyclists`).
pub(super) fn drive(
    game: &Game,
    streets: &mut Streets,
    me: Option<PlayerId>,
    entities: &[entity::Shared],
    now: Instant,
) {
    let Some(me) = me else {
        return;
    };
    let street = |e: &&entity::Shared| e.street && e.kind == Kind::Vehicle;
    streets
        .cyclists
        .keep(|id| entities.iter().any(|entity| entity.id == *id));
    for car in entities.iter().filter(street) {
        if car.simulator.is_some_and(|other| other != me) {
            streets.cyclists.of_another(car.id);
        }
    }
    let mut driving = BTreeMap::new();
    let mut driven = BTreeSet::new();
    for car in entities
        .iter()
        .filter(|e| e.street && e.kind == Kind::Vehicle && e.simulator == Some(me))
    {
        let Some(driver) = car
            .seats
            .iter()
            .find(|(seat, _)| *seat == DRIVER)
            .and_then(|(_, holder)| EntityId::new(holder.get()))
        else {
            continue;
        };
        if streets.driving.get(&driver) != Some(&car.generation) {
            if !tell(game, streets, driver, car) {
                continue;
            }
        } else if streets.pace.slowed(car.id, car.body.velocity, now)
            && let (Some(ped), Some(vehicle)) = (registry::ped(driver), registry::vehicle(car.id))
        {
            wander(game, ped, vehicle, WANDER_SPEED);
        }
        driving.insert(driver, car.generation);
        driven.insert(car.id);
    }
    streets.driving = driving;
    streets.pace.keep(&driven);
    walk_on(game, &mut streets.cyclists);
}

/// `driver` told to drive `car` at its new generation: false while the driver is not made or not
/// in the car yet.
fn tell(game: &Game, streets: &mut Streets, driver: EntityId, car: &entity::Shared) -> bool {
    let (Some(ped), Some(vehicle)) = (registry::ped(driver), registry::vehicle(car.id)) else {
        return false;
    };
    let arguments = [
        handle(ped),
        handle(vehicle),
        json!(false),
        json!(false),
        json!(false),
    ];
    if !game.bool(native!("IS_PED_IN_VEHICLE"), &arguments) {
        return false;
    }
    if is_bicycle(game, car.model) {
        let cyclists = &mut streets.cyclists;
        ride_or_walk(game, cyclists, (driver, ped), (car.id, vehicle));
    } else {
        let speed = cruise_at_handover(car.body.velocity);
        wander(game, ped, vehicle, speed);
        streets.pace.given(car.id, speed);
    }
    true
}

/// `ped`, at the wheel of `vehicle`, drives about at `speed` (metres a second).
fn wander(game: &Game, ped: u128, vehicle: u128, speed: f32) {
    game.run(
        native!("TASK_VEHICLE_DRIVE_WANDER"),
        &[
            handle(ped),
            handle(vehicle),
            json!(speed),
            json!(WANDER_STYLE),
            json!(false),
        ],
    );
}

/// The player dealing with the streets' own: in a street car (`arg` 1), or having hurt a
/// street pedestrian (`arg` 2). Once each.
pub(super) fn dealt(
    game: &Game,
    streets: &mut Streets,
    reading: &Reading,
    listed: &BTreeMap<EntityId, &entity::Shared>,
) {
    let dealt = &mut streets.dealt;
    // Forget what is no longer near.
    dealt.retain(|(id, _)| listed.contains_key(id));
    let mut deal = |id: EntityId, kind: Kind, arg: i32| {
        if dealt.insert((id, arg)) {
            telemetry::record(Record::Action {
                action: act::STREET,
                weapon: reading.weapon,
                entity: match kind {
                    Kind::Vehicle => Entity::Vehicle(id.get()),
                    _ => Entity::Ped(id.get()),
                },
                arg,
            });
        }
    };
    if let Some(car) = reading
        .vehicle
        .as_ref()
        .and_then(guid)
        .and_then(registry::vehicle_of)
        .filter(|id| listed.get(id).is_some_and(|shared| shared.street))
    {
        deal(car, Kind::Vehicle, 1);
    }
    for (id, ped, _) in registry::peds() {
        if listed.get(&id).is_some_and(|shared| shared.street)
            && game.bool(
                native!("HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY"),
                &[handle(ped), reading.ped.clone(), json!(true), json!(false)],
            )
        {
            deal(id, Kind::Ped, 2);
        }
    }
}
