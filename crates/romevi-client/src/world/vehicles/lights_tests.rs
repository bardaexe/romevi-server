// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::Instant;

use romevi_session::entity::status;

use super::lights::{empty_car_is_read, high_beams_to_write};
use super::shown::{REWRITE_EVERY, Shown};

/// A copy's high beams are written when they come on and when they go off, as what its
/// driver's game shows, and nothing is written while they stay as they were.
#[test]
fn high_beams_are_written_on_and_off_as_they_change() {
    let start = Instant::now();
    let mut shown = Shown::default();
    shown.update(status::LIGHTS, 0, start);
    let lit = status::LIGHTS | status::HIGH_BEAMS;
    let on = shown.update(lit, 0, start);
    assert_eq!(high_beams_to_write(lit, &on), Some(true));
    assert_eq!(high_beams_to_write(lit, &shown.update(lit, 0, start)), None);
    let off = shown.update(status::LIGHTS, 0, start);
    assert_eq!(high_beams_to_write(status::LIGHTS, &off), Some(false));
}

/// The game puts a copy's lights back by itself: a second on, its high beams are written
/// again, on as they were.
#[test]
fn high_beams_are_written_again_a_second_later() {
    let start = Instant::now();
    let mut shown = Shown::default();
    let lit = status::LIGHTS | status::HIGH_BEAMS;
    shown.update(lit, 0, start);
    assert_eq!(high_beams_to_write(lit, &shown.update(lit, 0, start)), None);
    let again = shown.update(lit, 0, start + REWRITE_EVERY);
    assert_eq!(high_beams_to_write(lit, &again), Some(true));
}

/// A car its driver left with the engine running keeps its lamps on: they are read with nobody
/// at the wheel, lit or not.
#[test]
fn an_empty_cars_lamps_are_read_while_its_engine_runs() {
    assert!(empty_car_is_read(true, 0));
    assert!(empty_car_is_read(true, status::LIGHTS));
}

/// With its engine off, an empty car's lamps are read while the server has one lit (hazards
/// left on), and once more after they read off: the server has them lit until it hears so.
#[test]
fn an_empty_cars_lamps_are_read_while_the_server_has_them_lit() {
    for lit in [
        status::LIGHTS,
        status::HIGH_BEAMS,
        status::HAZARD,
        status::INDICATOR_LEFT,
    ] {
        assert!(empty_car_is_read(false, lit));
    }
}

/// A dark parked car costs no reads: its engine is off and the server has no lamp of it lit.
#[test]
fn a_dark_parked_cars_lamps_are_not_read() {
    assert!(!empty_car_is_read(false, 0));
    assert!(!empty_car_is_read(
        false,
        status::PARKED | status::BRAKE_LIGHTS | status::HORN
    ));
}
