// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::entity::Body;

use super::push::{
    self, AT_REST, CLOSE_RATE, REST_DISTANCE, SNAP_BASE, SNAP_PER_SPEED, Seen, Snap, Step,
};
use super::track::{Mode, SNAP_LINE_EVERY, SUMMARY_EVERY, Track};

/// A heading of `degrees`, as a body carries a rotation.
fn heading(degrees: f32) -> [f32; 3] {
    let raw = if push::ROTATION_IN_RADIANS {
        degrees.to_radians()
    } else {
        degrees
    };
    [0.0, 0.0, raw]
}

/// The driver's car at `position`, going `velocity`, facing north.
fn wanted(position: [f32; 3], velocity: [f32; 3]) -> Body {
    Body {
        velocity,
        rotation: heading(0.0),
        ..Body::at(position, 0.0)
    }
}

fn seen(position: [f32; 3], velocity: [f32; 3]) -> Seen {
    Seen {
        position,
        rotation: heading(0.0),
        velocity,
    }
}

fn pushed(step: Step) -> ([f32; 3], bool) {
    match step {
        Step::Push { velocity, turn } => (velocity, turn),
        other => panic!("not pushed: {other:?}"),
    }
}

#[test]
fn a_copy_on_its_place_is_pushed_with_the_driver_s_velocity() {
    let step = push::ground(
        &seen([0.0, 0.0, 0.0], [0.0, 19.0, 0.3]),
        &wanted([0.0, 0.0, 0.0], [0.0, 20.0, 0.0]),
    );
    let (velocity, turn) = pushed(step);
    assert_eq!(velocity[..2], [0.0, 20.0]);
    // On its wheels its height is its own, within the driver's ± 2 m/s.
    assert_eq!(velocity[2], 0.3);
    assert!(!turn);
}

#[test]
fn the_gap_across_is_closed_in_about_half_a_second_within_a_limit() {
    // One metre behind at 10 m/s: the push adds what closes it at the close rate.
    let (velocity, _) = pushed(push::ground(
        &seen([0.0, 0.0, 0.0], [0.0, 10.0, 0.0]),
        &wanted([0.0, 1.0, 0.0], [0.0, 10.0, 0.0]),
    ));
    assert!((velocity[1] - (10.0 + CLOSE_RATE)).abs() < 1e-4);
    // Eight metres to the side at rest: at most 2.5 m/s added, along the gap.
    let (velocity, _) = pushed(push::ground(
        &seen([0.0, 0.0, 0.0], [0.0; 3]),
        &wanted([8.0, 0.0, 0.0], [0.0; 3]),
    ));
    assert!((velocity[0] - 2.5).abs() < 1e-4, "{velocity:?}");
    assert_eq!(velocity[1], 0.0);
    // At 40 m/s the limit is 7 m/s, not 2.5 + 8.
    let (velocity, _) = pushed(push::ground(
        &seen([0.0, 0.0, 0.0], [0.0, 40.0, 0.0]),
        &wanted([10.0, 0.0, 0.0], [0.0, 40.0, 0.0]),
    ));
    assert!((velocity[0] - 7.0).abs() < 1e-4, "{velocity:?}");
}

#[test]
fn the_snap_distance_grows_with_speed() {
    assert_eq!(push::snap_distance(0.0), SNAP_BASE);
    assert_eq!(push::snap_distance(40.0), SNAP_BASE + 40.0 * SNAP_PER_SPEED);
    assert_eq!(push::snap_distance(-40.0), push::snap_distance(40.0));
    assert_eq!(push::snap_distance(f32::NAN), SNAP_BASE);
    // 15 m off is put in place standing, pushed at 40 m/s (its limit is 22 m there).
    let at_rest = push::ground(
        &seen([0.0; 3], [0.0; 3]),
        &wanted([15.0, 0.0, 0.0], [0.0; 3]),
    );
    assert_eq!(at_rest, Step::Snap(Snap::Far));
    let fast = push::ground(
        &seen([0.0; 3], [0.0, 40.0, 0.0]),
        &wanted([0.0, 15.0, 0.0], [0.0, 40.0, 0.0]),
    );
    assert!(matches!(fast, Step::Push { .. }), "{fast:?}");
}

#[test]
fn a_copy_through_the_road_is_put_back_and_one_on_a_lower_road_is_not() {
    let falling = push::ground(
        &seen([0.0, 0.0, -6.0], [0.0, 20.0, -8.0]),
        &wanted([0.0, 0.0, 0.0], [0.0, 20.0, 0.0]),
    );
    assert_eq!(falling, Step::Snap(Snap::Under));
    // Six metres below and not falling: a lower road; pushed up gently at most.
    let (velocity, _) = pushed(push::ground(
        &seen([0.0, 0.0, -6.0], [0.0, 20.0, 0.0]),
        &wanted([0.0, 0.0, 0.0], [0.0, 20.0, 0.0]),
    ));
    assert_eq!(velocity[2], 3.0);
}

#[test]
fn a_copy_at_rest_on_its_place_is_left_alone() {
    let near = [REST_DISTANCE / 2.0, 0.0, 0.0];
    let still = push::ground(&seen(near, [0.0; 3]), &wanted([0.0; 3], [0.0; 3]));
    assert_eq!(still, Step::Rest);
    // The driver starting off is followed at once.
    let starting = push::ground(
        &seen(near, [0.0; 3]),
        &wanted([0.0; 3], [0.0, AT_REST * 2.0, 0.0]),
    );
    assert!(matches!(starting, Step::Push { .. }));
}

#[test]
fn a_copy_turned_off_the_driver_s_heading_or_tipped_is_turned() {
    let mut turned = seen([0.0; 3], [0.0; 3]);
    turned.rotation = heading(10.0);
    let (_, turn) = pushed(push::ground(&turned, &wanted([0.0; 3], [0.0; 3])));
    assert!(turn);
    // Across north (359 against 2 degrees) is a small turn.
    let mut across = seen([0.0; 3], [0.0, 10.0, 0.0]);
    across.rotation = heading(359.0);
    let mut driver = wanted([0.0; 3], [0.0, 10.0, 0.0]);
    driver.rotation = heading(2.0);
    let (_, turn) = pushed(push::ground(&across, &driver));
    assert!(!turn);
    assert!((push::turn_between(heading(359.0)[2], heading(2.0)[2]) - 3.0).abs() < 1e-3);
    // On its roof here (roll 170) while upright there.
    let mut roof = seen([0.0; 3], [0.0, 10.0, 0.0]);
    roof.rotation[1] = heading(170.0)[2];
    let (_, turn) = pushed(push::ground(&roof, &wanted([0.0; 3], [0.0, 10.0, 0.0])));
    assert!(turn);
}

#[test]
fn a_track_writes_one_line_every_few_seconds_and_counts_the_snaps() {
    let start = Instant::now();
    let mut track = Track::default();
    let (summary, changed) = track.note(Mode::Ground, 1.0, start);
    assert!(summary.is_none() && changed);
    assert!(track.snapped(start));
    assert!(!track.snapped(start + SNAP_LINE_EVERY / 2));
    assert!(track.snapped(start + SNAP_LINE_EVERY));
    let (summary, changed) = track.note(Mode::Ground, 3.0, start + Duration::from_secs(1));
    assert!(summary.is_none() && !changed);
    let (summary, _) = track.note(Mode::Ground, f32::NAN, start + SUMMARY_EVERY);
    let summary = summary.unwrap();
    assert_eq!((summary.frames, summary.snaps), (3, 3));
    assert_eq!((summary.off_mean, summary.off_most), (4.0 / 3.0, 3.0));
    // The next line starts afresh, and a new mode is said at once.
    let (summary, changed) = track.note(Mode::Air, 0.0, start + SUMMARY_EVERY);
    assert!(summary.is_none() && changed);
}
