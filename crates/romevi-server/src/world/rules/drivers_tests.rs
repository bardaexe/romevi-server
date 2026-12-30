// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Peds at the wheel told to drive: only from the driver's seat, and ended when the ped leaves
//! it, dies or its car is wrecked.
use std::time::Instant;

use romevi_session::DRIVER;
use romevi_session::entity::{Body, EntityId, Task, ped_flag};

use crate::world::World;
use crate::world::entities::{Refusal, holder};
use crate::world::rules::tests::{LIMITS, MODEL, world};

/// A world with player 1, a car, a ped at its wheel, one beside it and one on foot.
fn garage(now: Instant) -> (World<()>, EntityId, [EntityId; 3]) {
    let mut world = world(&[(1, [0.0; 3])], now);
    let (car, _) = world
        .create_vehicle("garage", MODEL, &Body::at([2.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    let mut ped = |x: f32| {
        world
            .create_ped("drivers", MODEL, ([x, 0.0, 0.0], 0.0), LIMITS)
            .unwrap()
            .0
    };
    let (driver, passenger, walker) = (ped(1.0), ped(3.0), ped(5.0));
    world
        .put_ped_in_vehicle(driver, (car, DRIVER), now)
        .unwrap();
    world.put_ped_in_vehicle(passenger, (car, 0), now).unwrap();
    (world, car, [driver, passenger, walker])
}

fn ended(world: &World<()>, ped: EntityId) -> bool {
    let detail = world.entities.get(ped).unwrap().ped().unwrap();
    detail.flags & ped_flag::TASK_ENDED != 0
}

/// The task names `romevi:pedTaskEnded` carries in `decisions`.
fn ended_names(decisions: &crate::world::decisions::Decisions) -> Vec<String> {
    decisions
        .resources
        .iter()
        .filter(|(_, event)| event.name == crate::world::peds::TASK_ENDED)
        .map(|(_, event)| event.args[0]["task"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn only_the_ped_at_the_wheel_drives() {
    let now = Instant::now();
    let (mut world, car, [driver, passenger, walker]) = garage(now);
    let drive = Task::drive(car, None).unwrap();
    for ped in [passenger, walker] {
        let refused = world.give_task(ped, drive.clone(), now).err();
        assert_eq!(refused, Some(Refusal::NotDriving));
    }
    // Not another car than its own.
    let (other, _) = world
        .create_vehicle("garage", MODEL, &Body::at([9.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    let elsewhere = Task::drive(other, None).unwrap();
    let refused = world.give_task(driver, elsewhere, now).err();
    assert_eq!(refused, Some(Refusal::NotDriving));
    world.give_task(driver, drive, now).unwrap();
    let to = Task::drive_to(car, [50.0, 0.0, 0.0], None, None).unwrap();
    world.give_task(driver, to, now).unwrap();
    assert!(world.keep_drivers().resources.is_empty(), "it drives on");
    assert!(!ended(&world, driver));
}

#[test]
fn a_drive_ends_once_when_the_driver_leaves_the_seat() {
    let now = Instant::now();
    let (mut world, car, [driver, ..]) = garage(now);
    world
        .give_task(driver, Task::drive(car, None).unwrap(), now)
        .unwrap();
    world.entities.leave(holder(driver));
    assert_eq!(ended_names(&world.keep_drivers()), ["drive"]);
    assert!(ended(&world, driver));
    assert!(world.keep_drivers().resources.is_empty(), "told once");
}

#[test]
fn a_drive_ends_when_the_driver_dies_or_the_car_is_wrecked() {
    let now = Instant::now();
    let (mut world, car, [driver, ..]) = garage(now);
    let to = Task::drive_to(car, [50.0, 0.0, 0.0], None, None).unwrap();
    world.give_task(driver, to.clone(), now).unwrap();
    world.set_ped_health(driver, 0.0).unwrap();
    assert_eq!(ended_names(&world.keep_drivers()), ["driveTo"]);
    world.revive_ped(driver, None, now).unwrap();
    world.give_task(driver, to, now).unwrap();
    world.wreck_vehicle(car).unwrap();
    assert_eq!(ended_names(&world.keep_drivers()), ["driveTo"]);
}
