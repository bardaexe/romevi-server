// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The copies' state (`super::state`) over a fake workshop: no game, the clock passed in.

use std::time::{Duration, Instant};

use romevi_session::entity::{ENTITY_BASE, EntityId, VehicleDetail};
use romevi_session::packet::ToServer;

use super::state::{
    CHECK_EVERY, Car, DIRT_EVERY, DIRT_REPORT_STEP, REPORT_AGAIN, SETTLE, States, Workshop,
};

/// What the fake game was asked, in order, and what it says.
#[derive(Debug, Default)]
struct Fake {
    calls: Vec<String>,
    running: bool,
    /// The copy's dirt, as the game reads it.
    dirt: Option<f32>,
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

    fn dirt(&mut self, _car: u128) -> Option<f32> {
        self.dirt
    }

    fn set_dirt(&mut self, car: u128, level: f32) {
        self.calls.push(format!("dirt {car} {level}"));
        self.dirt = Some(level);
    }

    fn wash(&mut self, car: u128) {
        self.calls.push(format!("wash {car}"));
    }
}

/// The tests' vehicle.
fn id() -> EntityId {
    EntityId::new(u64::from(ENTITY_BASE) + 1).unwrap()
}

/// A copy of [`id`] as game entity `guid`, with `view` in the views, that this game does not
/// simulate.
fn car(guid: u128, view: VehicleDetail) -> Car {
    Car {
        id: id(),
        guid,
        view,
        simulating: false,
    }
}

/// The copy this game simulates.
fn driven(guid: u128, view: VehicleDetail) -> Car {
    Car {
        simulating: true,
        ..car(guid, view)
    }
}

fn dirty(dirt: Option<u8>) -> VehicleDetail {
    VehicleDetail {
        dirt,
        ..VehicleDetail::default()
    }
}

/// What a step said of the dirt.
fn said(told: &[ToServer]) -> Vec<f32> {
    told.iter()
        .filter_map(|packet| match packet {
            ToServer::Dirt { dirt, .. } => Some(*dirt),
            _ => None,
        })
        .collect()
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

#[test]
fn a_copy_gets_the_views_dirt_and_is_washed_at_zero() {
    let start = Instant::now();
    let at = |steps: u32| start + DIRT_EVERY * steps;
    let mut states = States::default();
    let mut game = Fake::default();
    // Nothing known: nothing done.
    states.step(&mut game, &[car(7, dirty(None))], at(0));
    assert!(game.calls.is_empty());
    states.step(&mut game, &[car(7, dirty(Some(100)))], at(1));
    assert_eq!(game.calls, ["dirt 7 0.5"]);
    // The same again: left.
    states.step(&mut game, &[car(7, dirty(Some(100)))], at(2));
    assert_eq!(game.calls.len(), 1);
    // To 0: washed too; again at 0: left.
    states.step(&mut game, &[car(7, dirty(Some(0)))], at(3));
    states.step(&mut game, &[car(7, dirty(Some(0)))], at(4));
    assert_eq!(game.calls, ["dirt 7 0.5", "wash 7", "dirt 7 0"]);
    // Not looked at again before DIRT_EVERY; and a copy this game does not simulate is never read.
    game.dirt = Some(0.9);
    let told = states.step(&mut game, &[car(7, dirty(Some(200)))], at(4));
    assert!(told.is_empty() && game.calls.len() == 3);
    // A copy made again starts over.
    states.step(&mut game, &[car(8, dirty(Some(0)))], at(5));
    assert_eq!(game.calls[3..], ["wash 8", "dirt 8 0"]);
}

#[test]
fn the_simulated_car_s_dirt_is_said_by_steps_and_not_twice_too_soon() {
    let start = Instant::now();
    let at = |steps: u32| start + DIRT_EVERY * steps;
    let mut states = States::default();
    let mut game = Fake {
        dirt: Some(0.1),
        ..Fake::default()
    };
    // The views have none: said at once.
    assert_eq!(
        said(&states.step(&mut game, &[driven(7, dirty(None))], at(0))),
        [0.1]
    );
    // Not in the views yet: said again once REPORT_AGAIN passed (the next look).
    assert!(REPORT_AGAIN <= DIRT_EVERY);
    assert_eq!(
        said(&states.step(&mut game, &[driven(7, dirty(None))], at(1))),
        [0.1]
    );
    // In the views: a reading less than DIRT_REPORT_STEP away is not said; one that far is.
    let view = dirty(Some(20));
    game.dirt = Some(0.1 + DIRT_REPORT_STEP / 2.0);
    assert!(said(&states.step(&mut game, &[driven(7, view)], at(2))).is_empty());
    game.dirt = Some(0.1 + DIRT_REPORT_STEP);
    assert_eq!(
        said(&states.step(&mut game, &[driven(7, view)], at(3))).len(),
        1
    );
    // The views take it (28 steps); nearly clean is said, and the views take that (2 steps).
    game.dirt = Some(0.01);
    let told = states.step(&mut game, &[driven(7, dirty(Some(28)))], at(4));
    assert_eq!(said(&told), [0.01]);
    // Clean while the views are not: said, however small the step.
    game.dirt = Some(0.0);
    let told = states.step(&mut game, &[driven(7, dirty(Some(2)))], at(5));
    assert_eq!(said(&told), [0.0]);
    // Nothing is put on the car this game drives while the views say what it said.
    assert!(game.calls.is_empty());
}

#[test]
fn the_server_s_new_word_beats_the_reading() {
    let start = Instant::now();
    let at = |steps: u32| start + DIRT_EVERY * steps;
    let mut states = States::default();
    let mut game = Fake {
        dirt: Some(0.5),
        ..Fake::default()
    };
    assert_eq!(
        said(&states.step(&mut game, &[driven(7, dirty(None))], at(0))),
        [0.5]
    );
    // The views take what it said: nothing to do.
    let told = states.step(&mut game, &[driven(7, dirty(Some(100)))], at(1));
    assert!(told.is_empty() && game.calls.is_empty());
    // A resource washes it: put on (and washed), and not read back for SETTLE.
    game.dirt = Some(0.5);
    let told = states.step(&mut game, &[driven(7, dirty(Some(0)))], at(2));
    assert!(told.is_empty());
    assert_eq!(game.calls, ["wash 7", "dirt 7 0"]);
    game.dirt = Some(0.3);
    assert!(SETTLE < DIRT_EVERY);
    let soon = at(2) + DIRT_EVERY;
    // After SETTLE (the next look), the game's reading counts again.
    assert_eq!(
        said(&states.step(&mut game, &[driven(7, dirty(Some(0)))], soon)),
        [0.3]
    );
}
