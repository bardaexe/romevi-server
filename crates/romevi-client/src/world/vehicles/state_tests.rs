// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The copies' state (`super::state`) over a fake workshop: no game, the clock passed in.

use std::time::{Duration, Instant};

use romevi_session::entity::{ENTITY_BASE, EntityId, VehicleDetail};

use super::state::{CHECK_EVERY, Car, States, Workshop};

/// What the fake game was asked, in order, and what it says.
#[derive(Debug, Default)]
struct Fake {
    calls: Vec<String>,
    running: bool,
}

impl Workshop for Fake {
    fn engine_running(&mut self, _car: u128) -> bool {
        self.running
    }

    fn lock_engine(&mut self, car: u128) {
        self.calls.push(format!("lock {car}"));
        self.running = false;
    }

    fn unlock_engine(&mut self, car: u128) {
        self.calls.push(format!("unlock {car}"));
    }
}

/// The tests' vehicle.
fn id() -> EntityId {
    EntityId::new(u64::from(ENTITY_BASE) + 1).unwrap()
}

/// A copy of [`id`] as game entity `guid`, with `view` in the views.
fn car(guid: u128, view: VehicleDetail) -> Car {
    Car {
        id: id(),
        guid,
        view,
    }
}

fn locked(engine_locked: bool) -> VehicleDetail {
    VehicleDetail {
        engine_locked,
        ..VehicleDetail::default()
    }
}

#[test]
fn a_locked_engine_is_put_on_watched_and_taken_off() {
    let start = Instant::now();
    let at = |steps: u32| start + CHECK_EVERY * steps;
    let mut states = States::default();
    let mut game = Fake::default();
    // Never locked: nothing done.
    states.step(&mut game, &[car(7, locked(false))], at(0));
    assert!(game.calls.is_empty());
    // It becomes locked: put on once.
    states.step(&mut game, &[car(7, locked(true))], at(1));
    assert_eq!(game.calls, ["lock 7"]);
    // Not looked at again before CHECK_EVERY.
    game.running = true;
    states.step(
        &mut game,
        &[car(7, locked(true))],
        at(1) + Duration::from_millis(1),
    );
    assert_eq!(game.calls.len(), 1);
    // The watch: a running engine is stopped again, and counted; an engine off is left.
    states.step(&mut game, &[car(7, locked(true))], at(2));
    assert_eq!(game.calls, ["lock 7", "lock 7"]);
    assert_eq!(states.starts_stopped, 1);
    states.step(&mut game, &[car(7, locked(true))], at(3));
    assert_eq!(game.calls.len(), 2);
    // Unlocked: taken off once.
    states.step(&mut game, &[car(7, locked(false))], at(4));
    states.step(&mut game, &[car(7, locked(false))], at(5));
    assert_eq!(game.calls, ["lock 7", "lock 7", "unlock 7"]);
}

#[test]
fn a_new_copy_of_a_locked_vehicle_starts_over() {
    let start = Instant::now();
    let at = |steps: u32| start + CHECK_EVERY * steps;
    let mut states = States::default();
    let mut game = Fake::default();
    states.step(&mut game, &[car(7, locked(true))], at(0));
    // The copy was made again: the new one is locked too.
    states.step(&mut game, &[car(8, locked(true))], at(1));
    assert_eq!(game.calls, ["lock 7", "lock 8"]);
    // A vehicle that left the view is forgotten: when it comes back, it is put on again.
    states.step(&mut game, &[], at(2));
    states.step(&mut game, &[car(8, locked(true))], at(3));
    assert_eq!(game.calls, ["lock 7", "lock 8", "lock 8"]);
}
