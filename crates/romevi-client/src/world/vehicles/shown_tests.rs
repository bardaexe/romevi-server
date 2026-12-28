// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::entity::{door, status};

use super::shown::{
    DOOR_SWING, HORN_AGAIN, HeldDoors, REWRITE_EVERY, Shown, describe, doors_to_write,
};

/// At a new generation only the doors the server names are written, and of those only the ones
/// the game shows otherwise, a truck's door 31 as any other.
#[test]
fn only_the_doors_the_server_names_and_the_game_shows_otherwise_are_written() {
    let (front_left, front_right, boot) = (1 << 0, 1 << 2, 1 << 5);
    assert_eq!(doors_to_write(boot, boot, boot), 0, "as told already");
    assert_eq!(doors_to_write(0, front_right, front_right), front_right);
    // The player opened the front left by hand: a change of the boot leaves it be.
    assert_eq!(doors_to_write(front_left, boot, boot), boot);
    assert_eq!(doors_to_write(front_left, 0, door::KNOWN), front_left);
    assert_eq!(doors_to_write(0, door::KNOWN, door::KNOWN), door::KNOWN);
    let last = 1 << 31;
    assert_eq!(doors_to_write(front_left, last, last), last);
}

/// A door told to open is reported open while it swings, so no game sees it shut again; it is
/// let go once it reads open, or once the swing is over.
#[test]
fn a_swinging_door_is_reported_as_told_until_it_reads_so() {
    let start = Instant::now();
    let boot = 1 << 5;
    let mut held = HeldDoors::default();
    assert_eq!(held.report(0b1, start), 0b1, "nothing held");
    held.hold(boot, boot, start);
    let soon = start + Duration::from_millis(100);
    assert_eq!(held.report(0, soon), boot);
    assert_eq!(
        held.report(0b1, soon),
        0b1 | boot,
        "other doors read as they are"
    );
    assert_eq!(held.report(boot, soon), boot);
    assert_eq!(held, HeldDoors::default(), "it reads open: let go");
    assert_eq!(
        held.report(0, soon),
        0,
        "a player shuts it afterwards: shut"
    );
    // One that never reads as told is let go after the swing.
    held.hold(boot, boot, start);
    assert_eq!(held.report(0, start + DOOR_SWING), 0);
    // Held shut the same way.
    held.hold(boot, 0, start);
    assert_eq!(held.report(boot, soon), 0);
}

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

/// A door the game would not open or shut yet (its model was still loading) is written again the
/// next frame, and again until it is written; the other doors are not.
#[test]
fn a_door_the_game_refused_is_written_again_until_it_is_written() {
    let start = Instant::now();
    let (front_left, boot) = (1 << 0, 1 << 5);
    let mut shown = Shown::default();
    shown.update(0, front_left, start);
    let soon = start + Duration::from_millis(100);
    let shut = shown.update(0, boot, soon);
    assert_eq!(shut.doors, front_left | boot);
    shown.not_written(front_left);
    let again = shown.update(0, boot, soon);
    assert_eq!(again.doors, front_left, "the refused door alone");
    shown.not_written(front_left);
    assert_eq!(shown.update(0, boot, soon).doors, front_left);
    assert_eq!(shown.update(0, boot, soon).doors, 0, "written: done");
    // Refused on a new copy's first frame too.
    let mut new = Shown::default();
    assert_eq!(new.update(0, 0, start).doors, door::KNOWN);
    new.not_written(boot);
    assert_eq!(new.update(0, 0, soon).doors, boot);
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
        describe(
            status::SIREN | status::HORN | status::HAZARD,
            0b10_0001 | 1 << 7
        ),
        "siren, horn, hazard lights; doors 0, 5, 7 open"
    );
}

/// A siren whose sound goes off with its lights left on is a change of its own, worth a line,
/// and said so; it is not written again with the lights.
#[test]
fn a_siren_s_sound_going_off_alone_is_a_change() {
    let start = Instant::now();
    let mut shown = Shown::default();
    shown.update(status::SIREN, 0, start);
    let muted = shown.update(status::SIREN | status::SIREN_MUTED, 0, start);
    assert_eq!(muted.flags, status::SIREN_MUTED);
    assert!(muted.line);
    let again = shown.update(
        status::SIREN | status::SIREN_MUTED,
        0,
        start + REWRITE_EVERY,
    );
    assert_eq!(again.flags & (status::SIREN | status::SIREN_MUTED), 0);
    assert_eq!(
        describe(status::LIGHTS | status::SIREN | status::SIREN_MUTED, 0),
        "lights, siren (muted); doors shut"
    );
}
