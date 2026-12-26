// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The copies' state (`super::state`) over a fake workshop: no game, the clock passed in.

use std::time::{Duration, Instant};

use romevi_session::entity::{ENTITY_BASE, EntityId, VehicleDetail};
use romevi_session::handling::Handling;
use romevi_session::packet::ToServer;
use romevi_session::plate::{MAX_PLATE, Plate};

use super::state::{
    CHECK_EVERY, Car, DIRT_EVERY, DIRT_REPORT_STEP, FIREPROOF_AGAIN, REPORT_AGAIN, SETTLE, States,
    Workshop,
};
use super::state_fuel::TankReading;
use super::state_plate::{PLATE_EVERY, PLATE_REBUILD_WAIT, Reading};

/// What the fake game was asked, in order, and what it says.
#[derive(Debug, Default)]
pub(super) struct Fake {
    pub(super) calls: Vec<String>,
    running: bool,
    /// The copy's dirt, as the game reads it.
    dirt: Option<f32>,
    /// The copy's tank, as the game reads it.
    pub(super) tank: Option<TankReading>,
    /// The game build has the plate's layout; how often that was asked.
    plates: bool,
    asked_plates: u32,
    /// The copy's plate in memory; none: it cannot be read.
    plate: Option<Reading>,
    /// The game builds a written plate at once (clears the rebuild bit).
    rebuilds: bool,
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

    fn fireproof(&mut self, car: u128, on: bool) {
        self.calls.push(format!("fireproof {car} {on}"));
    }

    fn freeze(&mut self, car: u128, on: bool) {
        self.calls.push(format!("freeze {car} {on}"));
    }

    fn handle(&mut self, car: u128, handling: Handling) {
        let Handling {
            power,
            top_speed,
            grip,
        } = handling;
        self.calls
            .push(format!("handle {car} {power}/{top_speed}/{grip}"));
    }

    fn invincible(&mut self, car: u128, on: bool, hurt_here: bool) {
        self.calls
            .push(format!("invincible {car} {on} {hurt_here}"));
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

    fn tank(&mut self, _car: u128) -> Option<TankReading> {
        self.tank
    }

    fn set_fuel(&mut self, car: u128, level: f32) {
        self.calls.push(format!("fuel {car} {level}"));
        if let Some(tank) = &mut self.tank {
            tank.level = level;
        }
    }

    fn plates_supported(&mut self) -> bool {
        self.asked_plates += 1;
        self.plates
    }

    fn plate(&mut self, _car: u128) -> Option<Reading> {
        self.plate
    }

    fn write_plate(&mut self, car: u128, text: [u8; MAX_PLATE]) -> bool {
        let Some(plate) = &mut self.plate else {
            return false;
        };
        self.calls.push(format!(
            "plate {car} {}",
            String::from_utf8_lossy(&text).trim_end_matches('\0')
        ));
        *plate = Reading {
            text,
            rebuilding: !self.rebuilds,
        };
        true
    }
}

/// A game whose copy's plate reads `text` (NUL padded).
fn plated(text: &[u8]) -> Fake {
    let mut padded = [0; MAX_PLATE];
    padded[..text.len()].copy_from_slice(text);
    Fake {
        plates: true,
        plate: Some(Reading {
            text: padded,
            rebuilding: false,
        }),
        rebuilds: true,
        ..Fake::default()
    }
}

fn with_plate(text: &str) -> VehicleDetail {
    VehicleDetail {
        plate: Some(Plate::new(text).unwrap()),
        ..VehicleDetail::default()
    }
}

/// What a step said of the plate.
fn plates_said(told: &[ToServer]) -> Vec<String> {
    told.iter()
        .filter_map(|packet| match packet {
            ToServer::Plate { plate, .. } => Some(plate.clone()),
            _ => None,
        })
        .collect()
}

/// The tests' vehicle.
fn id() -> EntityId {
    EntityId::new(u64::from(ENTITY_BASE) + 1).unwrap()
}

/// A copy of [`id`] as game entity `guid`, with `view` in the views, that this game does not
/// simulate.
pub(super) fn car(guid: u128, view: VehicleDetail) -> Car {
    Car {
        id: id(),
        guid,
        view,
        simulating: false,
    }
}

/// The copy this game simulates.
pub(super) fn driven(guid: u128, view: VehicleDetail) -> Car {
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

#[test]
fn the_views_plate_is_written_when_the_copy_s_differs() {
    let start = Instant::now();
    let at = |steps: u32| start + PLATE_EVERY * steps;
    let mut states = States::default();
    let mut game = plated(b"12ABC345");
    // The views have none and this game does not simulate it: nothing.
    states.step(&mut game, &[car(7, VehicleDetail::default())], at(0));
    assert!(game.calls.is_empty());
    // The views have one: written once; the same again is left.
    states.step(&mut game, &[car(7, with_plate("ROME VI"))], at(1));
    states.step(&mut game, &[car(7, with_plate("ROME VI"))], at(2));
    assert_eq!(game.calls, ["plate 7 ROME VI"]);
    // The game changed it (a reset): put back at the next look, not before.
    game.plate.as_mut().unwrap().text = *b"99XYZ999";
    states.step(&mut game, &[car(7, with_plate("ROME VI"))], at(2));
    assert_eq!(game.calls.len(), 1);
    states.step(&mut game, &[car(7, with_plate("ROME VI"))], at(3));
    assert_eq!(game.calls[1], "plate 7 ROME VI");
    // The copy this game simulates gets the views' plate too.
    states.step(&mut game, &[driven(7, with_plate("A"))], at(4));
    assert_eq!(game.calls[2], "plate 7 A");
    // The layout was asked about once.
    assert_eq!(game.asked_plates, 1);
}

#[test]
fn a_plate_not_rebuilt_is_seen_once_and_a_build_without_the_layout_does_nothing() {
    let start = Instant::now();
    let mut states = States::default();
    let mut game = Fake {
        rebuilds: false,
        ..plated(b"12ABC345")
    };
    states.step(&mut game, &[car(7, with_plate("ROME VI"))], start);
    assert!(game.plate.unwrap().rebuilding);
    // Looked at again after PLATE_REBUILD_WAIT: the bit is still set (logged once); nothing
    // is written again, as the text is the views'.
    let later = start + PLATE_REBUILD_WAIT;
    states.step(&mut game, &[car(7, with_plate("ROME VI"))], later);
    states.step(
        &mut game,
        &[car(7, with_plate("ROME VI"))],
        later + PLATE_EVERY,
    );
    assert_eq!(game.calls.len(), 1);
    // Without the layout: never read, never written, asked once.
    let mut states = States::default();
    let mut game = Fake {
        plates: false,
        ..plated(b"12ABC345")
    };
    for step in 0..3 {
        let told = states.step(
            &mut game,
            &[driven(7, with_plate("ROME VI"))],
            start + PLATE_EVERY * step,
        );
        assert!(plates_said(&told).is_empty());
    }
    assert!(game.calls.is_empty());
    assert_eq!(game.asked_plates, 1);
}

#[test]
fn the_simulator_says_the_plate_the_game_made() {
    let start = Instant::now();
    let at = |steps: u32| start + PLATE_EVERY * steps;
    let none = VehicleDetail::default();
    let mut states = States::default();
    // Not made yet (first byte 0): nothing said.
    let mut game = plated(b"");
    assert!(plates_said(&states.step(&mut game, &[driven(7, none)], at(0))).is_empty());
    // Made: said; not again within REPORT_AGAIN, then again while the views have none.
    game.plate.as_mut().unwrap().text = *b"12ABC345";
    assert_eq!(
        plates_said(&states.step(&mut game, &[driven(7, none)], at(1))),
        ["12ABC345"]
    );
    assert!(PLATE_EVERY < REPORT_AGAIN);
    assert!(plates_said(&states.step(&mut game, &[driven(7, none)], at(2))).is_empty());
    let again = at(1) + REPORT_AGAIN;
    assert_eq!(
        plates_said(&states.step(&mut game, &[driven(7, none)], again)),
        ["12ABC345"]
    );
    // A text that is not a plate (lower case) is not said; nor by a game that does not
    // simulate the car.
    game.plate.as_mut().unwrap().text = *b"abc\0\0\0\0\0";
    let later = again + REPORT_AGAIN;
    assert!(plates_said(&states.step(&mut game, &[driven(7, none)], later)).is_empty());
    game.plate.as_mut().unwrap().text = *b"XYZ\0\0\0\0\0";
    let told = states.step(&mut game, &[car(7, none)], later + REPORT_AGAIN);
    assert!(plates_said(&told).is_empty());
    assert!(game.calls.is_empty());
}

fn fireproof(on: bool) -> VehicleDetail {
    VehicleDetail {
        fireproof: on,
        ..VehicleDetail::default()
    }
}

#[test]
fn a_fireproof_copy_has_its_switches_put_on_again_and_taken_off_once() {
    let start = Instant::now();
    let mut states = States::default();
    let mut game = Fake::default();
    // Never fireproof: nothing done.
    states.step(&mut game, &[car(7, fireproof(false))], start);
    assert!(game.calls.is_empty());
    // It becomes fireproof: put on at the next look.
    let next = start + CHECK_EVERY;
    states.step(&mut game, &[car(7, fireproof(true))], next);
    assert_eq!(game.calls, ["fireproof 7 true"]);
    // Not again before FIREPROOF_AGAIN, then once more.
    states.step(&mut game, &[car(7, fireproof(true))], next + CHECK_EVERY);
    assert_eq!(game.calls.len(), 1);
    let later = start + FIREPROOF_AGAIN;
    states.step(&mut game, &[car(7, fireproof(true))], later);
    assert_eq!(game.calls, ["fireproof 7 true", "fireproof 7 true"]);
    // No longer fireproof: taken off once.
    states.step(&mut game, &[car(7, fireproof(false))], later + CHECK_EVERY);
    states.step(
        &mut game,
        &[car(7, fireproof(false))],
        later + CHECK_EVERY * 2,
    );
    assert_eq!(game.calls[2..], ["fireproof 7 false"]);
}

#[test]
fn a_new_copy_of_a_fireproof_vehicle_gets_the_switches_and_an_old_one_is_left() {
    let start = Instant::now();
    let mut states = States::default();
    let mut game = Fake::default();
    states.step(&mut game, &[car(7, fireproof(true))], start);
    // Made again as another game entity: the new copy is given them; nothing taken from the
    // old one, which is gone.
    states.step(&mut game, &[car(8, fireproof(true))], start + CHECK_EVERY);
    assert_eq!(game.calls, ["fireproof 7 true", "fireproof 8 true"]);
}

#[test]
fn a_held_and_an_invincible_copy_have_their_switches_until_the_views_let_go() {
    let start = Instant::now();
    let mut states = States::default();
    let mut game = Fake::default();
    let seen = |frozen, invincible| {
        let view = VehicleDetail {
            frozen,
            invincible,
            ..VehicleDetail::default()
        };
        [car(7, view)]
    };
    let hurt_here = seen(false, false)[0].simulating;
    states.step(&mut game, &seen(true, false), start);
    assert_eq!(game.calls, ["freeze 7 true"]);
    states.step(&mut game, &seen(true, true), start + CHECK_EVERY);
    assert_eq!(game.calls[1..], [format!("invincible 7 true {hurt_here}")]);
    // Both again after a while, then each taken off once.
    let later = start + FIREPROOF_AGAIN;
    states.step(&mut game, &seen(true, true), later);
    assert_eq!(game.calls.len(), 4);
    for after in 1..3 {
        states.step(&mut game, &seen(false, false), later + CHECK_EVERY * after);
    }
    assert_eq!(
        game.calls[4..],
        [
            "freeze 7 false".to_owned(),
            format!("invincible 7 false {hurt_here}")
        ]
    );
}

#[test]
fn a_changed_copy_drives_so_until_the_views_take_it_back() {
    let start = Instant::now();
    let mut states = States::default();
    let mut game = Fake::default();
    let seen = |power, grip| {
        let handling = Handling {
            power,
            top_speed: 0,
            grip,
        };
        let view = VehicleDetail {
            handling,
            ..VehicleDetail::default()
        };
        [car(7, view)]
    };
    states.step(&mut game, &seen(0, 0), start);
    assert!(game.calls.is_empty());
    for looks in 1..3 {
        states.step(&mut game, &seen(50, -30), start + CHECK_EVERY * looks);
    }
    assert_eq!(game.calls, ["handle 7 50/0/-30"]);
    states.step(&mut game, &seen(50, -30), start + FIREPROOF_AGAIN);
    assert_eq!(game.calls.len(), 2);
    states.step(&mut game, &seen(0, 0), start + FIREPROOF_AGAIN * 2);
    assert_eq!(game.calls[2..], ["handle 7 0/0/0"]);
}
