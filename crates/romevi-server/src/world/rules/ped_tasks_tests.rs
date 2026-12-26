// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Tasks a ped takes on foot only: fleeing from someone and cowering.
use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::entity::{Body, EntityId, Task};

use crate::world::World;
use crate::world::entities::Refusal;
use crate::world::routing::Sky;
use crate::world::rules::tests::{LIMITS, MODEL, world};

/// A world with players 1 and 2, a ped beside them and a car.
fn street(now: Instant) -> (World<()>, EntityId, EntityId) {
    let mut world = world(&[(1, [0.0; 3]), (2, [3.0, 0.0, 0.0])], now);
    let (ped, _) = world
        .create_ped("crowd", MODEL, ([1.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    let (car, _) = world
        .create_vehicle("garage", MODEL, &Body::at([2.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    (world, ped, car)
}

fn task_of(world: &World<()>, ped: EntityId) -> (Task, u16) {
    let detail = world.entities.get(ped).unwrap().ped().unwrap();
    (detail.task.clone(), detail.task_number)
}

#[test]
fn a_ped_on_foot_flees_and_cowers_each_with_a_new_number() {
    let now = Instant::now();
    let (mut world, ped, _) = street(now);
    world.give_task(ped, Task::Flee { target: 1 }, now).unwrap();
    assert_eq!(task_of(&world, ped), (Task::Flee { target: 1 }, 1));
    world.give_task(ped, Task::Cower, now).unwrap();
    assert_eq!(task_of(&world, ped), (Task::Cower, 2));
    // From another ped too.
    let (other, _) = world
        .create_ped("crowd", MODEL, ([4.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    let from_ped = Task::Flee {
        target: u64::from(other.get()),
    };
    world.give_task(ped, from_ped.clone(), now).unwrap();
    assert_eq!(task_of(&world, ped), (from_ped, 3));
}

#[test]
fn a_seated_ped_neither_flees_nor_cowers() {
    let now = Instant::now();
    let (mut world, ped, car) = street(now);
    world.put_ped_in_vehicle(ped, (car, 0), now).unwrap();
    let before = task_of(&world, ped);
    for task in [Task::Flee { target: 1 }, Task::Cower] {
        assert_eq!(
            world.give_task(ped, task, now).err(),
            Some(Refusal::InVehicle)
        );
    }
    assert_eq!(task_of(&world, ped), before);
}

#[test]
fn a_flight_from_nobody_itself_or_another_bucket_is_refused() {
    let now = Instant::now();
    let (mut world, ped, car) = street(now);
    let flee = |target: u64| Task::Flee { target };
    // A player who is not here, a ped that is not, and a vehicle are nobody to flee from.
    for target in [9, u64::from(ped.get()) + 50, u64::from(car.get())] {
        let refused = world.give_task(ped, flee(target), now).err();
        assert_eq!(refused, Some(Refusal::Unknown), "{target}");
    }
    assert_eq!(
        world.give_task(ped, flee(u64::from(ped.get())), now).err(),
        Some(Refusal::State)
    );
    assert_eq!(
        world.give_task(ped, flee(0), now).err(),
        Some(Refusal::State)
    );
    world
        .set_player_bucket(PlayerId::new(2), 4, (Sky::NOON, now))
        .unwrap();
    assert_eq!(
        world.give_task(ped, flee(2), now).err(),
        Some(Refusal::Bucket)
    );
    assert_eq!(task_of(&world, ped).1, 0, "no task was given");
}

#[test]
fn a_place_given_to_a_fleeing_ped_ends_its_flight_and_not_its_cowering() {
    let now = Instant::now();
    let (mut world, ped, _) = street(now);
    world.give_task(ped, Task::Flee { target: 1 }, now).unwrap();
    world.place_entity(ped, [5.0, 5.0, 0.0], now).unwrap();
    assert_eq!(task_of(&world, ped).0, Task::Stand);
    world.give_task(ped, Task::Cower, now).unwrap();
    world.place_entity(ped, [6.0, 5.0, 0.0], now).unwrap();
    assert_eq!(task_of(&world, ped).0, Task::Cower);
}
