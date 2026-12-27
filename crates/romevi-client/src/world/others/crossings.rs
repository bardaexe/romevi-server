// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Other players' cars passing other players on foot: in this game a remote driver's car and a
//! remote walker are shown from two different moments of their own games, so they can overlap
//! here though they never touched in either owner's game. While one comes close to the other,
//! the two bodies are kept from touching (`SET_ENTITY_NO_COLLISION_ENTITY`, both ways, for this
//! frame only, as [`super::pass_through`] does), so the walker's stand-in is neither thrown nor
//! knocked limp by a car it was never hit by. A fall is still shown when the walker's own game
//! reports one, and damage stays the server's, from the reports of the games concerned.
//!
//! The local player's ped and car are never in a pair: what touches them is this game's own
//! physics.

use std::collections::BTreeMap;

use romevi_session::{Action, PlayerId, Transform, action};
use serde_json::{Value, json};

use super::pass_through::{self, BODIES_A_PLAYER, NO_COLLISION_LIST_MOST, USING_ANY_SEAT};
use super::stand_in::StandIn;
use crate::game::{Game, entity, native};
use crate::world::registry;

/// How far across (metres, on the ground) a car and a walker may be apart to be kept from
/// touching: a car's half length and a stride or two of the walker's.
pub(super) const CROSSING_FLAT: f32 = 5.0;
/// How far up or down (metres) they may be apart: a walker on a bridge above a road or in a
/// tunnel under it is no pair.
pub(super) const CROSSING_HEIGHT: f32 = 2.0;
/// The most pairs kept from touching a frame, the nearest ones.
pub(super) const CROSSING_PAIRS: usize = 8;
/// The most close pairs kept while comparing, nearest first, whatever the crowd: the frame's
/// pairs are taken from these.
pub(super) const CROSSING_CHECKS: usize = 16;

// A remote body's no-collision list holds the local player's ped and car
// ([`super::pass_through`]) and at most one entry for each pair it is in here, with room left
// for the game's own.
const _: () = assert!(BODIES_A_PLAYER + CROSSING_PAIRS < NO_COLLISION_LIST_MOST);
const _: () = assert!(CROSSING_PAIRS <= CROSSING_CHECKS);

/// A player's body here: whose it is, this game's entity, and where its player has it.
pub(super) type Placed = (PlayerId, u128, [f32; 3]);

/// What decides whether a stand-in on foot may be kept from touching a car.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Footing {
    /// Its player is on foot (their pose names no ride).
    pub(super) on_foot: bool,
    /// Its player's motion, whose dead and limp flags their own game reports.
    pub(super) action: Action,
    /// The server says it is carried ([`super::carry`]).
    pub(super) carried: bool,
    /// A resource fastened it to something ([`super::fastened`]).
    pub(super) fastened: bool,
    /// It was put where its player is once made.
    pub(super) placed: bool,
}

/// Whether a stand-in counts as a walker: on foot, placed, neither held by a carry or a
/// fastening nor down by what its player's game reports (a fall its owner reported is shown).
pub(super) fn walks(footing: Footing) -> bool {
    footing.on_foot
        && footing.placed
        && !footing.carried
        && !footing.fastened
        && !footing.action.has(action::RAGDOLL | action::DEAD)
}

/// The car and walker entities kept from touching this frame: a car and a walker of different
/// players within [`CROSSING_FLAT`] across and [`CROSSING_HEIGHT`] up or down, nearest first,
/// at most [`CROSSING_PAIRS`], never with `own_car` (the car the local player sits in).
pub(super) fn pairs(
    cars: &[Placed],
    walkers: &[Placed],
    own_car: Option<u128>,
) -> Vec<(u128, u128)> {
    close_pairs(cars, walkers, own_car)
        .into_iter()
        .take(CROSSING_PAIRS)
        .map(|(_, car, walker)| (car, walker))
        .collect()
}

/// The close pairs of [`pairs`], each with its squared distance, nearest first: at most
/// [`CROSSING_CHECKS`] are kept.
pub(super) fn close_pairs(
    cars: &[Placed],
    walkers: &[Placed],
    own_car: Option<u128>,
) -> Vec<(f32, u128, u128)> {
    let mut kept: Vec<(f32, u128, u128)> = Vec::with_capacity(CROSSING_CHECKS + 1);
    for (driver, car, car_at) in cars.iter().filter(|(_, car, _)| Some(*car) != own_car) {
        for (walker_player, walker, walker_at) in walkers {
            if walker_player == driver {
                continue;
            }
            let Some(apart) = closeness(*car_at, *walker_at) else {
                continue;
            };
            let place = kept.partition_point(|(kept_apart, ..)| *kept_apart <= apart);
            if place < CROSSING_CHECKS {
                kept.insert(place, (apart, *car, *walker));
                kept.truncate(CROSSING_CHECKS);
            }
        }
    }
    kept
}

/// The squared distance of two places close enough to be a pair; none when they are not.
fn closeness(one: [f32; 3], other: [f32; 3]) -> Option<f32> {
    let [across_x, across_y, up] = [0, 1, 2].map(|axis| one[axis] - other[axis]);
    let flat = across_x * across_x + across_y * across_y;
    (flat <= CROSSING_FLAT * CROSSING_FLAT && up.abs() <= CROSSING_HEIGHT).then_some(flat + up * up)
}

/// Once a frame, after the stand-ins were moved: the close pairs of a remote driver's car and a
/// remote walker's stand-in (`list`, of `players`) kept from touching.
pub(super) fn tick(
    game: &Game,
    list: &BTreeMap<PlayerId, StandIn>,
    players: &[(PlayerId, Transform)],
) {
    let walkers = walkers(list, players);
    if walkers.is_empty() {
        return;
    }
    let cars = cars(game, list, players);
    if cars.is_empty() {
        return;
    }
    let own_car = game.ped().and_then(|ped| car_of(game, &ped));
    for (car, walker) in pairs(&cars, &walkers, own_car) {
        if !game.valid(car) || !game.valid(walker) {
            continue;
        }
        let (car, walker) = (entity(car), entity(walker));
        pass_through::pass(game, &car, &walker);
        pass_through::pass(game, &walker, &car);
    }
}

/// The live stand-ins that count as walkers ([`walks`]), where their players are.
fn walkers(list: &BTreeMap<PlayerId, StandIn>, players: &[(PlayerId, Transform)]) -> Vec<Placed> {
    players
        .iter()
        .filter_map(|(id, pose)| {
            let stand_in = list.get(id).filter(|stand_in| !stand_in.dead)?;
            let guid = stand_in.ped.live()?;
            let footing = Footing {
                on_foot: pose.ride().is_none(),
                action: pose.action(),
                carried: super::carry::carried(*id),
                fastened: registry::fastened(*id),
                placed: stand_in.placed,
            };
            walks(footing).then_some((*id, guid, pose.position()))
        })
        .collect()
}

/// The cars live stand-ins drive (a shared vehicle's copy or a private one, whichever the game
/// has the ped in), where their drivers' games have them.
fn cars(
    game: &Game,
    list: &BTreeMap<PlayerId, StandIn>,
    players: &[(PlayerId, Transform)],
) -> Vec<Placed> {
    players
        .iter()
        .filter_map(|(id, pose)| {
            let ride = pose.ride().filter(|ride| ride.drives())?;
            let stand_in = list.get(id).filter(|stand_in| !stand_in.dead)?;
            let car = car_of(game, &entity(stand_in.ped.live()?))?;
            Some((*id, car, ride.position))
        })
        .collect()
}

/// The vehicle `ped` is in, as this game's entity.
fn car_of(game: &Game, ped: &Value) -> Option<u128> {
    let car = game.entity(
        native!("GET_VEHICLE_PED_IS_USING"),
        &[ped.clone(), json!(USING_ANY_SEAT)],
    )?;
    u128::from_str_radix(car.as_str()?, 16)
        .ok()
        .filter(|guid| *guid != 0)
}
