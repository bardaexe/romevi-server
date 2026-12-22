// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A locked vehicle's wheel.

use std::time::Instant;

use romevi_session::entity::{Body, EntityId, Kind};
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
