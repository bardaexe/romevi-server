// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A vehicle's parts, the world's rules alone: who is told what, whose reading counts.
use std::time::Instant;

use romevi_session::entity::EntityId;
use romevi_session::vehicle_parts::{FittedReading, PartList, VehicleFitting};
use romevi_session::{Order, PlayerId, VehicleLook};
use serde_json::json;

use super::state_tests::{car, connection, world};
use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::Refusal;
use crate::world::roster::Requester;

/// The player whose game simulates the tests' car and can fit everything, and one with an older game.
const SIMULATES: u64 = 1;
const OLDER: u64 = 2;

fn member(id: u64) -> Requester {
    let id = PlayerId::new(id);
    Requester {
        id,
        connection: connection(id),
    }
}

fn reading(car: EntityId, revision: u32, parts: &[u32]) -> FittedReading {
    FittedReading {
        entity: car.get(),
        revision,
        parts: PartList(parts.to_vec()),
        ..FittedReading::default()
    }
}

/// What the game that fits everything is told of the car.
fn fitting(decisions: &Decisions) -> VehicleFitting {
    let mut told = decisions.orders.iter().filter_map(|(player, order)| {
        let Order::VehicleParts(told) = order else {
            return None;
        };
        assert_eq!(player.get(), SIMULATES, "an older game cannot read it");
        Some(told.vehicles[0].clone())
    });
    told.next().expect("the order vehicleParts")
}

/// What the older game is told of the car: its parts by a resource's word.
fn look(decisions: &Decisions) -> Option<Vec<u32>> {
    decisions.orders.iter().find_map(|(player, order)| {
        let Order::VehicleLooks(told) = order else {
            return None;
        };
        assert_eq!(player.get(), OLDER);
        Some(told.looks[0].2.clone())
    })
}

fn world_and_car() -> (World<()>, EntityId) {
    let mut world = world(Instant::now());
    let car = car(&mut world);
    world.parts_support(&member(SIMULATES)).unwrap();
    (world, car)
}

#[test]
fn each_game_is_told_a_change_the_way_it_knows() {
    let (mut world, car) = world_and_car();
    let set = world
        .set_vehicle_look(car, VehicleLook::new(0, vec![5, 6]))
        .unwrap();
    assert!(set.everyone.is_empty());
    assert_eq!(fitting(&set).on, [5, 6]);
    assert_eq!(look(&set), Some(vec![5, 6]));
    let changed = world.change_vehicle_parts(car, (vec![7], vec![5])).unwrap();
    let told = fitting(&changed);
    assert_eq!((told.on, told.off), (vec![6, 7], vec![5]));
    assert_eq!(look(&changed), Some(vec![6, 7]));
    let cleared = world.clear_vehicle_look(car).unwrap();
    let told = fitting(&cleared);
    assert!(told.on.is_empty());
    assert_eq!(told.off, [5, 6, 7]);
    assert_eq!(look(&cleared), Some(vec![]));
}

#[test]
fn only_the_simulating_games_reading_counts_and_the_resources_hear_of_a_shop() {
    let (mut world, car) = world_and_car();
    let other = world.read_parts(&member(OLDER), reading(car, 0, &[1, 2]));
    assert!(other.unwrap().is_empty());
    let first = world
        .read_parts(&member(SIMULATES), reading(car, 0, &[1, 2]))
        .unwrap();
    assert!(first.resources.is_empty(), "how it came is no change");
    assert_eq!(fitting(&first).fitted.0, [1, 2]);

    let paint = world.change_vehicle_parts(car, (vec![3], vec![])).unwrap();
    assert_eq!(fitting(&paint).revision, 1);
    let crossed = world.read_parts(&member(SIMULATES), reading(car, 0, &[1, 9]));
    assert!(crossed.unwrap().is_empty());
    world
        .read_parts(&member(SIMULATES), reading(car, 1, &[1, 3]))
        .unwrap();

    // The player drives it to a shop.
    let shop = world
        .read_parts(&member(SIMULATES), reading(car, 1, &[1, 4]))
        .unwrap();
    let (source, event) = &shop.resources[0];
    assert_eq!(*source, SIMULATES);
    assert_eq!(event.name, "romevi:vehiclePartsChanged");
    let body = json!({"vehicle": car.get(), "added": [4], "removed": [3]});
    assert_eq!(event.args, [body]);
    assert!(world.vehicle_looks.get(car).is_none(), "the paint is gone");
}

#[test]
fn a_game_that_says_it_can_is_told_every_vehicle_and_a_stranger_nothing() {
    let (mut world, car) = world_and_car();
    world
        .read_parts(&member(SIMULATES), reading(car, 0, &[1, 2]))
        .unwrap();
    let told = world.parts_support(&member(OLDER)).unwrap();
    assert_eq!(told.orders.len(), 1);
    assert_eq!(told.orders[0].0.get(), OLDER);
    let stranger = Requester {
        connection: 0,
        ..member(OLDER)
    };
    assert!(world.parts_support(&stranger).is_err());
}

#[test]
fn a_livery_replaces_the_one_of_its_layer() {
    let (mut world, car) = world_and_car();
    let mut worn = reading(car, 0, &[1, 6]);
    worn.liveries = [6, 0];
    world.read_parts(&member(SIMULATES), worn).unwrap();
    let other = world.set_vehicle_livery(car, (0, Some(8))).unwrap();
    let told = fitting(&other);
    assert_eq!((told.on, told.off), (vec![8], vec![6]));
    let second = world.set_vehicle_livery(car, (1, Some(9))).unwrap();
    assert_eq!(fitting(&second).on, [8, 9]);
    assert_eq!(world.vehicle_parts.liveries(car), Some([8, 9]));
    let none = world.set_vehicle_livery(car, (0, None)).unwrap();
    assert_eq!(fitting(&none).on, [9]);
    let gone = EntityId::new(u64::from(car.get()) + 1).unwrap();
    assert_eq!(
        world.set_vehicle_livery(gone, (0, None)).err(),
        Some(Refusal::Unknown)
    );
}
