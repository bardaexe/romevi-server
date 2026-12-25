// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::cell::Cell;
use std::time::{Duration, Instant};

use romevi_session::order::Sits;
use romevi_session::sit::{HELD_WITHIN, Sit};
use romevi_session::{Action, Order, PlayerId, Transform, action};

use super::sit::{
    CHECK_EVERY, RESTARTS, SAME_SEAT, STARTS_MAX, STARTS_WINDOW, Sitting, Start, Step, of, orders,
    wanted,
};

const SEAT: [f32; 3] = [5.0, 6.0, 7.0];
const BENCH: u32 = 0x0BAD_CAFE;

fn bench() -> Sit {
    Sit {
        scenario: BENCH,
        at: SEAT,
        heading: 90.0,
    }
}

fn pose(off: f32, flags: u16) -> Transform {
    Transform::new([SEAT[0] + off, SEAT[1], SEAT[2]], 0.0)
        .unwrap()
        .with_action(Action {
            flags,
            ..Action::default()
        })
        .unwrap()
}

fn at(t: Instant, ms: u64) -> Instant {
    t + Duration::from_millis(ms)
}

#[test]
fn the_server_s_sits_are_kept_by_player_and_bad_ones_dropped() {
    // Players of their own, so other tests' orders do not meet these.
    let (one, two) = (900_001, 900_002);
    let bad = Sit {
        heading: f32::NAN,
        ..bench()
    };
    orders(&[Order::Sits(Sits {
        players: vec![(one, Some(bench())), (two, Some(bad))],
    })]);
    assert_eq!(of(PlayerId::new(one)), Some(bench()));
    assert_eq!(of(PlayerId::new(two)), None);
    orders(&[Order::Sits(Sits {
        players: vec![(one, None)],
    })]);
    assert_eq!(of(PlayerId::new(one)), None);
}

#[test]
fn a_stand_in_sits_only_while_its_player_is_on_foot_alive_and_at_the_seat() {
    assert_eq!(wanted(Some(bench()), &pose(1.0, 0)), Some(bench()));
    assert_eq!(wanted(Some(bench()), &pose(HELD_WITHIN + 0.5, 0)), None);
    assert_eq!(wanted(Some(bench()), &pose(0.0, action::DEAD)), None);
    assert_eq!(wanted(Some(bench()), &pose(0.0, action::IN_VEHICLE)), None);
    assert_eq!(wanted(None, &pose(0.0, 0)), None);
}

#[test]
fn a_sit_starts_at_the_nearest_point_and_stops_gently() {
    let (mut sitting, t) = (Sitting::default(), Instant::now());
    let plays = || true;
    assert_eq!(sitting.step(None, t, &plays), Step::Nothing);
    assert_eq!(
        sitting.step(Some(bench()), t, &plays),
        Step::Start(Start::Nearest(bench()))
    );
    assert!(sitting.holds());
    // The same seat, a little moved: nothing more.
    let settled = Sit {
        at: [SEAT[0] + SAME_SEAT / 2.0, SEAT[1], SEAT[2]],
        ..bench()
    };
    assert_eq!(
        sitting.step(Some(settled), at(t, 10), &plays),
        Step::Nothing
    );
    assert_eq!(sitting.step(None, at(t, 20), &plays), Step::Stop);
    assert!(!sitting.holds());
    assert_eq!(sitting.step(None, at(t, 30), &plays), Step::Nothing);
}

#[test]
fn a_sit_is_read_back_started_again_and_given_up() {
    let (mut sitting, t) = (Sitting::default(), Instant::now());
    let asked = Cell::new(0);
    let never = || {
        asked.set(asked.get() + 1);
        false
    };
    sitting.step(Some(bench()), t, &never);
    // Not before a check is due.
    assert_eq!(
        sitting.step(Some(bench()), at(t, 100), &never),
        Step::Nothing
    );
    assert_eq!(asked.get(), 0);
    let every = CHECK_EVERY.as_millis() as u64;
    let mut starts = Vec::new();
    for check in 1..=u64::from(RESTARTS) {
        starts.push(sitting.step(Some(bench()), at(t, check * every), &never));
    }
    assert_eq!(
        starts,
        vec![
            Step::Start(Start::Scenario(bench())),
            Step::Start(Start::Nearest(bench())),
            Step::Start(Start::Scenario(bench())),
        ]
    );
    let last = at(t, (u64::from(RESTARTS) + 1) * every);
    assert_eq!(
        sitting.step(Some(bench()), last, &never),
        Step::GiveUp(bench())
    );
    assert!(!sitting.holds(), "the stand-in follows its player again");
    // Given up: never asked again, and no stop of a sit that does not play.
    let asked_before = asked.get();
    assert_eq!(
        sitting.step(Some(bench()), at(last, every * 3), &never),
        Step::Nothing
    );
    assert_eq!(asked.get(), asked_before);
    assert_eq!(
        sitting.step(None, at(last, every * 4), &never),
        Step::Nothing
    );
}

#[test]
fn a_seat_without_a_scenario_is_started_again_at_the_nearest_point() {
    let (mut sitting, t) = (Sitting::default(), Instant::now());
    let point_alone = Sit {
        scenario: 0,
        ..bench()
    };
    let never = || false;
    sitting.step(Some(point_alone), t, &never);
    let due = at(t, CHECK_EVERY.as_millis() as u64);
    assert_eq!(
        sitting.step(Some(point_alone), due, &never),
        Step::Start(Start::Nearest(point_alone))
    );
}

#[test]
fn new_seats_are_started_only_so_often() {
    let (mut sitting, t) = (Sitting::default(), Instant::now());
    let plays = || true;
    let seat = |n: u32| Sit {
        scenario: n,
        ..bench()
    };
    for n in 1..=u32::from(STARTS_MAX) {
        assert!(matches!(
            sitting.step(Some(seat(n)), t, &plays),
            Step::Start(_)
        ));
    }
    // Over the budget: the sit it played stops, and no new one starts.
    assert_eq!(sitting.step(Some(seat(99)), t, &plays), Step::Stop);
    assert_eq!(sitting.step(Some(seat(99)), t, &plays), Step::Nothing);
    assert!(!sitting.holds());
    let later = t + STARTS_WINDOW;
    assert!(matches!(
        sitting.step(Some(seat(99)), later, &plays),
        Step::Start(_)
    ));
}

#[test]
fn a_seat_s_heading_reaches_the_game_in_radians() {
    let sit = Sit {
        heading: 90.0,
        ..bench()
    };
    let arguments = super::sit::at_seat(&serde_json::json!("0A"), &sit);
    let heading = arguments[3].as_f64().unwrap();
    assert!((heading - std::f64::consts::FRAC_PI_2).abs() < 1e-6);
}
