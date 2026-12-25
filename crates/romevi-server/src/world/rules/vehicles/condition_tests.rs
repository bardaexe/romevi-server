// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A vehicle's broken parts (protocol 34), the world's rules alone.
use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::condition::VehicleCondition;
use romevi_session::entity::{Body, EntityId, FULL_HEALTH, PackedBody, Report, status};
use serde_json::json;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::Refusal;

use super::state_tests::{car, member, world};

/// The player whose game simulates the tests' car, and another.
const DRIVER_ID: u64 = 1;
const OTHER_ID: u64 = 2;

fn broken(doors_off: u16, tyres_burst: u8, windows_gone: u16) -> VehicleCondition {
    VehicleCondition {
        doors_off,
        tyres_burst,
        windows_gone,
        repairs: 0,
    }
}

/// `condition` under repair count `repairs`.
fn under(repairs: u8, condition: VehicleCondition) -> VehicleCondition {
    VehicleCondition {
        repairs,
        ..condition
    }
}

/// What the views carry of `car`.
fn held(world: &World<()>, car: EntityId) -> VehicleCondition {
    let entity = world.entities.get(car).unwrap();
    entity.packed().detail.vehicle_detail().condition
}

fn read(world: &mut World<()>, id: u64, car: EntityId, reading: VehicleCondition) -> Decisions {
    world
        .read_condition(&member(id), (car.get(), reading))
        .unwrap()
}

/// The simulating game reports `car` with `body`, in its sync numbered `sequence`.
fn report(world: &mut World<()>, car: EntityId, body: &Body, sequence: u32) -> bool {
    let generation = world.entities.get(car).unwrap().generation;
    world.entities.report(
        PlayerId::new(DRIVER_ID),
        sequence,
        &Report {
            id: car,
            generation,
            body: PackedBody::pack(body).unwrap(),
        },
    )
}

#[test]
fn the_simulator_s_readings_add_parts_and_others_are_let_go() {
    let mut world = world(Instant::now());
    let car = car(&mut world);
    let told = read(&mut world, DRIVER_ID, car, broken(0b10, 0, 0));
    assert_eq!(held(&world, car), broken(0b10, 0, 0));
    assert_eq!(told.resources.len(), 1);
    let (source, event) = &told.resources[0];
    assert_eq!(
        (*source, event.name.as_str()),
        (0, "romevi:vehicleConditionChanged")
    );
    assert_eq!(
        event.args[0],
        json!({
            "vehicle": car.get(),
            "condition": {"doorsOff": [1], "tyresBurst": [], "windowsGone": []},
            "previous": {"doorsOff": [], "tyresBurst": [], "windowsGone": []},
        })
    );
    // A reading without the door mends nothing, and adds its tyre; the same again is no news.
    let told = read(&mut world, DRIVER_ID, car, broken(0, 0b1, 0));
    assert_eq!(held(&world, car), broken(0b10, 0b1, 0));
    assert_eq!(told.resources.len(), 1);
    let again = read(&mut world, DRIVER_ID, car, broken(0b10, 0b1, 0));
    assert!(again.resources.is_empty());
    // Not from a game that does not simulate it, nor a part there is not, nor another count.
    for (from, reading) in [
        (OTHER_ID, broken(0b100, 0, 0)),
        (DRIVER_ID, broken(0, 0x40, 0)),
        (DRIVER_ID, under(1, broken(0b100, 0, 0))),
    ] {
        assert!(read(&mut world, from, car, reading).resources.is_empty());
        assert_eq!(held(&world, car), broken(0b10, 0b1, 0));
    }
}

#[test]
fn a_part_a_resource_takes_away_is_a_repair_and_one_it_adds_is_not() {
    let mut world = world(Instant::now());
    let car = car(&mut world);
    world.set_condition(car, broken(0b11, 0, 0b1)).unwrap();
    assert_eq!(held(&world, car), broken(0b11, 0, 0b1));
    let told = world.set_condition(car, broken(0b11, 0b1, 0b1)).unwrap();
    assert_eq!(held(&world, car).repairs, 0);
    assert_eq!(told.resources.len(), 1);
    let same = world.set_condition(car, broken(0b11, 0b1, 0b1)).unwrap();
    assert!(same.resources.is_empty());
    world.set_condition(car, broken(0b01, 0, 0)).unwrap();
    assert_eq!(held(&world, car), under(1, broken(0b01, 0, 0)));
    // A reading made before that repair is let go; one made after it counts.
    read(&mut world, DRIVER_ID, car, broken(0b11, 0, 0));
    assert_eq!(held(&world, car), under(1, broken(0b01, 0, 0)));
    read(&mut world, DRIVER_ID, car, under(1, broken(0, 0b10, 0)));
    assert_eq!(held(&world, car), under(1, broken(0b01, 0b10, 0)));
    assert!(matches!(
        world.set_condition(car, broken(0, 0, 0x1000)),
        Err(Refusal::State)
    ));
}

#[test]
fn a_repair_empties_counts_and_fills_the_health() {
    let mut world = world(Instant::now());
    let car = car(&mut world);
    world.set_condition(car, broken(0b1, 0b1, 0b1)).unwrap();
    let damaged = Body {
        engine: 300.0,
        body: 200.0,
        ..Body::at([0.0; 3], 0.0)
    };
    assert!(report(&mut world, car, &damaged, 1));
    let told = world.repair_vehicle(car).unwrap();
    assert_eq!(told.resources.len(), 1);
    assert_eq!(held(&world, car), under(1, broken(0, 0, 0)));
    let body = world.entities.get(car).unwrap().body.unpack().unwrap();
    assert_eq!((body.engine, body.body), (FULL_HEALTH, FULL_HEALTH));
    // A whole car is repaired again (its dents), which is no news of its parts.
    let told = world.repair_vehicle(car).unwrap();
    assert!(told.resources.is_empty());
    assert_eq!(held(&world, car).repairs, 2);
}

#[test]
fn a_wreck_or_a_car_that_is_gone_is_neither_broken_nor_repaired() {
    let mut world = world(Instant::now());
    let car = car(&mut world);
    world.wreck_vehicle(car).unwrap();
    assert!(matches!(world.repair_vehicle(car), Err(Refusal::Destroyed)));
    assert!(matches!(
        world.set_condition(car, broken(0b1, 0, 0)),
        Err(Refusal::Destroyed)
    ));
    let told = read(&mut world, DRIVER_ID, car, broken(0b1, 0, 0));
    assert!(told.resources.is_empty() && held(&world, car).whole());
    world.delete_entity(car);
    assert!(matches!(world.repair_vehicle(car), Err(Refusal::Unknown)));
}

/// The owner's rule: a server change to a simulated vehicle never makes its simulating game take
/// the whole body up, so a moving car is not set back.
#[test]
fn a_moving_simulated_car_keeps_its_motion_through_every_change() {
    let mut world = world(Instant::now());
    let car = car(&mut world);
    // Driven: at 40 m along x, at 25 m/s, its engine running and its body damaged.
    let moving = Body {
        flags: status::ENGINE,
        velocity: [25.0, 0.0, 0.0],
        body: 400.0,
        ..Body::at([40.0, 0.0, 0.0], 0.0)
    };
    let generation = world.entities.get(car).unwrap().generation;
    assert!(report(&mut world, car, &moving, 1));
    let motion = |world: &World<()>| {
        let body = world.entities.get(car).unwrap().body;
        (body.position, body.velocity, body.rotation, body.flags)
    };
    let before = motion(&world);
    read(&mut world, DRIVER_ID, car, broken(0b1, 0, 0));
    world.set_condition(car, broken(0b11, 0b1, 0b1)).unwrap();
    world.set_condition(car, broken(0b10, 0, 0)).unwrap();
    world.repair_vehicle(car).unwrap();
    // The same generation: nothing to take up. The held body still moves as it was reported.
    assert_eq!(world.entities.get(car).unwrap().generation, generation);
    assert_eq!(motion(&world), before);
    // The simulator's next report, further on, is taken as before.
    let further = Body {
        body: FULL_HEALTH,
        position: [41.0, 0.0, 0.0],
        ..moving
    };
    assert!(report(&mut world, car, &further, 2));
    let body = world.entities.get(car).unwrap().body.unpack().unwrap();
    assert_eq!(body.position[0], 41.0);
}
