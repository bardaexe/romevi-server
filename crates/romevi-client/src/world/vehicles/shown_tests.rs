// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::entity::{door, status};

use super::shown::{HORN_AGAIN, REWRITE_EVERY, Shown, describe};

#[test]
fn a_new_copy_is_shown_everything_then_only_what_changes() {
    let start = Instant::now();
    let mut shown = Shown::default();
    let first = shown.update(status::ENGINE | status::LIGHTS, 0b100, start);
    assert_eq!((first.flags, first.doors), (status::KNOWN, door::KNOWN));
    assert!(first.line && !first.horn && !first.silence && !first.braked);
    let soon = start + Duration::from_millis(100);
    let same = shown.update(status::ENGINE | status::LIGHTS, 0b100, soon);
    assert_eq!((same.flags, same.doors), (0, 0));
    assert!(!same.line);
    // The left indicator and a door: just those, and worth a line.
    let turned = shown.update(
        status::ENGINE | status::LIGHTS | status::INDICATOR_LEFT,
        0b101,
        soon,
    );
    assert_eq!((turned.flags, turned.doors), (status::INDICATOR_LEFT, 1));
    assert!(turned.line);
}

#[test]
fn brake_lights_are_counted_not_written_to_the_log_and_the_game_s_resets_are_undone() {
    let start = Instant::now();
    let mut shown = Shown::default();
    shown.update(status::LIGHTS, 0, start);
    let braking = shown.update(status::LIGHTS | status::BRAKE_LIGHTS, 0, start);
    assert_eq!(braking.flags, status::BRAKE_LIGHTS);
    assert!(braking.braked && !braking.line);
    assert!(
        !shown
            .update(status::LIGHTS | status::BRAKE_LIGHTS, 0, start)
            .braked
    );
    // A second on, the lights and indicators are written again; the engine and siren are not.
    let again = shown.update(
        status::LIGHTS | status::BRAKE_LIGHTS,
        0,
        start + REWRITE_EVERY,
    );
    assert_ne!(again.flags & status::LIGHTS, 0);
    assert_ne!(again.flags & status::HAZARD, 0);
    assert_eq!(again.flags & (status::ENGINE | status::SIREN), 0);
    assert!(!again.line);
}

#[test]
fn a_held_horn_sounds_again_before_it_ends_and_stops_when_let_go() {
    let start = Instant::now();
    let mut shown = Shown::default();
    shown.update(0, 0, start);
    assert!(shown.update(status::HORN, 0, start).horn);
    assert!(!shown.update(status::HORN, 0, start + HORN_AGAIN / 2).horn);
    assert!(shown.update(status::HORN, 0, start + HORN_AGAIN).horn);
    let let_go = shown.update(0, 0, start + HORN_AGAIN * 2);
    assert!(let_go.silence && !let_go.horn && let_go.line);
    assert!(!shown.update(0, 0, start + HORN_AGAIN * 3).silence);
}

#[test]
fn what_a_car_shows_is_said_in_words() {
    assert_eq!(describe(0, 0), "nothing on; doors shut");
    assert_eq!(
        describe(
            status::ENGINE | status::LIGHTS | status::HIGH_BEAMS | status::INDICATOR_RIGHT,
            0
        ),
        "engine, lights, high beams, right indicator; doors shut"
    );
    assert_eq!(
        describe(status::SIREN | status::HORN | status::HAZARD, 0b10_0001),
        "siren, horn, hazard lights; doors 0, 5 open"
    );
}
