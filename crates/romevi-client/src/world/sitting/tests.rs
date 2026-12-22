// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::packet::ToServer;
use romevi_session::sit::{REPORT_WITHIN, Sit};

use super::report;
use super::watch::{ENDED, HELD, Point, SETTLED_AT_MOST, STILL_FOR, Seen, Watch};

const SEAT: [f32; 3] = [10.0, 20.0, 30.0];
const BENCH: u32 = 0x0BAD_CAFE;

fn at(t: Instant, ms: u64) -> Instant {
    t + Duration::from_millis(ms)
}

fn bench() -> Option<Point> {
    Some(Point {
        at: SEAT,
        heading: -90.0,
        scenario: BENCH,
    })
}

fn none() -> Option<Point> {
    None
}

/// The player this frame: in a scenario or not, at `position`.
fn seen<'a>(using: bool, position: [f32; 3], point: &'a dyn Fn() -> Option<Point>) -> Seen<'a> {
    Seen {
        able: true,
        using,
        position,
        heading: 450.0,
        point,
    }
}

/// A player in a scenario at `SEAT` from `t` for `ms`, every 50 ms: the last frame's sit.
fn sit_for(
    watch: &mut Watch,
    t: Instant,
    ms: u64,
    point: &dyn Fn() -> Option<Point>,
) -> Option<Sit> {
    let mut last = None;
    for step in 0..=ms / 50 {
        last = watch.step(&seen(true, SEAT, point), at(t, step * 50));
    }
    last
}

#[test]
fn a_sit_is_told_once_the_scenario_held_and_the_player_settled() {
    let (mut watch, t) = (Watch::default(), Instant::now());
    let mut first = None;
    for step in 0..40u64 {
        // Sitting down for 400 ms: moving, then still.
        let y = SEAT[1] - (0.4 - 0.1 * step.min(4) as f32).max(0.0);
        let now = at(t, step * 50);
        let told = watch.step(&seen(true, [SEAT[0], y, SEAT[2]], &bench), now);
        if told.is_some() && first.is_none() {
            first = Some(step * 50);
        }
    }
    let first = first.expect("told at last");
    assert!(first >= 200 + STILL_FOR.as_millis() as u64, "{first} ms");
    assert!(first >= HELD.as_millis() as u64);
    let sit = watch.step(&seen(true, SEAT, &bench), at(t, 3000)).unwrap();
    // The game's point, its heading brought into a turn.
    assert_eq!((sit.scenario, sit.at, sit.heading), (BENCH, SEAT, 270.0));
}

#[test]
fn without_a_point_the_seat_is_where_the_player_settled() {
    let (mut watch, t) = (Watch::default(), Instant::now());
    let sit = sit_for(&mut watch, t, 1000, &none).expect("sits");
    assert_eq!((sit.scenario, sit.at, sit.heading), (0, SEAT, 90.0));
    // A point the game names far off is not the seat.
    let far = || {
        Some(Point {
            at: [SEAT[0] + REPORT_WITHIN + 1.0, SEAT[1], SEAT[2]],
            heading: 0.0,
            scenario: BENCH,
        })
    };
    let mut watch = Watch::default();
    let sit = sit_for(&mut watch, t, 1000, &far).expect("sits");
    assert_eq!((sit.scenario, sit.at), (BENCH, SEAT));
}

#[test]
fn a_player_who_never_keeps_still_is_settled_at_last() {
    let (mut watch, t) = (Watch::default(), Instant::now());
    let mut told = None;
    for step in 0..=(SETTLED_AT_MOST.as_millis() as u64 / 50) {
        let wobble = if step % 2 == 0 { 0.0 } else { 0.1 };
        let position = [SEAT[0] + wobble, SEAT[1], SEAT[2]];
        told = watch.step(&seen(true, position, &none), at(t, step * 50));
        if step * 50 < HELD.as_millis() as u64 {
            assert_eq!(told, None);
        }
    }
    assert!(told.is_some());
}

#[test]
fn a_sit_outlasts_a_flicker_and_ends_with_the_scenario() {
    let (mut watch, t) = (Watch::default(), Instant::now());
    assert!(sit_for(&mut watch, t, 1000, &bench).is_some());
    assert!(
        watch
            .step(&seen(false, SEAT, &bench), at(t, 1050))
            .is_some(),
        "a flicker"
    );
    assert!(watch.step(&seen(true, SEAT, &bench), at(t, 1100)).is_some());
    assert!(
        watch
            .step(&seen(false, SEAT, &bench), at(t, 1150))
            .is_some()
    );
    let ended = at(t, 1150 + ENDED.as_millis() as u64);
    assert_eq!(watch.step(&seen(false, SEAT, &bench), ended), None);
    // The next scenario starts afresh: not told at once.
    assert_eq!(watch.step(&seen(true, SEAT, &bench), at(t, 1600)), None);
}

#[test]
fn a_sit_ends_at_once_when_the_player_cannot_sit_or_leaves_the_seat() {
    let (mut watch, t) = (Watch::default(), Instant::now());
    assert!(sit_for(&mut watch, t, 1000, &bench).is_some());
    let unable = Seen {
        able: false,
        ..seen(true, SEAT, &bench)
    };
    assert_eq!(watch.step(&unable, at(t, 1050)), None);
    assert_eq!(watch.step(&seen(true, SEAT, &bench), at(t, 1100)), None);

    let mut watch = Watch::default();
    assert!(sit_for(&mut watch, t, 1000, &bench).is_some());
    let off = [SEAT[0] + REPORT_WITHIN + 0.1, SEAT[1], SEAT[2]];
    assert_eq!(watch.step(&seen(true, off, &bench), at(t, 1050)), None);
    assert!(watch.step(&seen(true, SEAT, &bench), at(t, 1100)).is_some());
}

#[test]
fn the_point_is_asked_for_once() {
    let asked = std::cell::Cell::new(0);
    let point = || {
        asked.set(asked.get() + 1);
        bench()
    };
    let (mut watch, t) = (Watch::default(), Instant::now());
    sit_for(&mut watch, t, 2000, &point);
    assert_eq!(asked.get(), 1);
}

#[test]
fn the_server_hears_a_sit_only_when_it_changes() {
    let seat = Sit {
        scenario: BENCH,
        at: SEAT,
        heading: 90.0,
    };
    let mut told = None;
    assert_eq!(report(&mut told, None), None);
    assert_eq!(
        report(&mut told, Some(seat)),
        Some(ToServer::Sit { sit: Some(seat) })
    );
    assert_eq!(report(&mut told, Some(seat)), None);
    assert_eq!(report(&mut told, None), Some(ToServer::Sit { sit: None }));
}
