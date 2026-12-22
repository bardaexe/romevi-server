// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A locked vehicle: its wheel and where its simulating game may take it.

use std::time::Instant;

use romevi_session::entity::{Body, EntityId, Kind, PackedBody, Report};
use romevi_session::{DRIVER, PlayerId};

use super::*;

fn car(registry: &mut Registry) -> EntityId {
    registry
        .create(
            Kind::Vehicle,
            0xC0FFEE,
            &Body::at([0.0; 3], 0.0),
            Origin::Resource("garage".into()),
        )
        .unwrap()
}

fn at(id: EntityId, generation: u32, x: f32) -> Report {
    Report {
        id,
        generation,
        body: PackedBody::pack(&Body::at([x, 0.0, 0.0], 0.0)).unwrap(),
    }
}

fn generation(registry: &Registry, id: EntityId) -> u32 {
    registry.get(id).unwrap().generation
}

#[test]
fn a_passenger_of_a_locked_vehicle_cannot_take_its_wheel() {
    let now = Instant::now();
    let mut registry = Registry::default();
    let id = car(&mut registry);
    let (driver, passenger) = (PlayerId::new(1), PlayerId::new(2));
    let near = Some([1.0, 0.0, 0.0]);
    registry.sit(driver, id, DRIVER, near, false, now).unwrap();
    registry.sit(passenger, id, 1, near, false, now).unwrap();
    registry.set_locked(id, true).unwrap();
    // The one at the wheel before the lock keeps it.
    assert!(registry.may_sit(driver, id, DRIVER, near).is_ok());
    registry.leave(driver);
    assert_eq!(
        registry.may_sit(passenger, id, DRIVER, None),
        Err(Refusal::Locked)
    );
    // Moving among the other seats inside is still allowed, and an unlocked wheel is free.
    assert!(registry.may_sit(passenger, id, 2, None).is_ok());
    registry.set_locked(id, false).unwrap();
    assert!(registry.may_sit(passenger, id, DRIVER, None).is_ok());
}

#[test]
fn nobody_drives_a_locked_vehicle_away_from_where_it_was_locked() {
    let mut registry = Registry::default();
    let id = car(&mut registry);
    let near = PlayerId::new(3);
    registry.set_locked(id, true).unwrap();
    registry.hand(id, Some(near));
    let taken = generation(&registry, id);
    // Pushed a little: taken.
    assert!(registry.report(near, 1, &at(id, taken, 4.0)));
    assert_eq!(registry.get(id).unwrap().position()[0], 4.0);
    // Taken off past the reach: refused, and the game is made to take the server's place up.
    assert!(!registry.report(near, 2, &at(id, taken, LOCKED_REACH + 1.0)));
    assert_eq!(registry.get(id).unwrap().position()[0], 4.0);
    assert_ne!(generation(&registry, id), taken);
    // Unlocked, it goes where its simulator takes it.
    registry.set_locked(id, false).unwrap();
    let now_taken = generation(&registry, id);
    assert!(registry.report(near, 3, &at(id, now_taken, 100.0)));
}

#[test]
fn the_driver_at_the_wheel_before_the_lock_drives_it_anywhere() {
    let now = Instant::now();
    let mut registry = Registry::default();
    let id = car(&mut registry);
    let driver = PlayerId::new(1);
    registry
        .sit(driver, id, DRIVER, Some([1.0, 0.0, 0.0]), false, now)
        .unwrap();
    registry.set_locked(id, true).unwrap();
    let taken = generation(&registry, id);
    assert!(registry.report(driver, 1, &at(id, taken, 200.0)));
    // Left there, it stays near where its driver left it.
    registry.leave(driver);
    registry.hand(id, Some(PlayerId::new(4)));
    let next = generation(&registry, id);
    assert!(registry.report(PlayerId::new(4), 2, &at(id, next, 205.0)));
    assert!(!registry.report(PlayerId::new(4), 3, &at(id, next, 260.0)));
}
