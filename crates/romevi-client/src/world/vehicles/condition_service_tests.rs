// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own Repair at a gas station on a copy (`super::condition_service`), over the fake
//! body shop of the condition's tests: no game, the clock passed in.

use std::time::Instant;

use romevi_session::entity::FULL_HEALTH;
use romevi_session::features::Features;
use romevi_session::packet::ToServer;

use super::condition::{Car, Conditions, KEEP_EVERY};
use super::condition_service::{ANSWER_WAIT, Answer, BESIDE, Service, open, serviced};
use super::condition_tests::{Fake, copy, driven, parts};

/// The copy with a door off in the views, at a station whose Repair the player may have bought.
fn at_the_station() -> Car {
    Car {
        serviced: true,
        ..copy(parts(0b1, 0, 0, 0))
    }
}

/// What was said, as the packets' names.
fn said(told: &[ToServer]) -> Vec<&'static str> {
    told.iter()
        .map(|packet| match packet {
            ToServer::Repaired { .. } => "repaired",
            ToServer::Condition { .. } => "condition",
            other => panic!("{other:?}"),
        })
        .collect()
}

/// The copy put as the views have it, then the game's service repairs it.
fn repaired_by_the_station(car: Car, now: Instant) -> (Conditions, Fake) {
    let (mut conditions, mut shop) = (Conditions::default(), Fake::default());
    conditions.step(&mut shop, &[car], now);
    shop.broken.clear();
    shop.calls.clear();
    (conditions, shop)
}

#[test]
fn a_copy_mended_at_a_station_is_said_once_and_left_whole_for_the_answer() {
    let now = Instant::now();
    let car = at_the_station();
    let (mut conditions, mut shop) = repaired_by_the_station(car, now);
    let told = conditions.step(&mut shop, &[car], now + KEEP_EVERY * 2);
    assert_eq!(said(&told), ["repaired"]);
    assert!(matches!(told[0], ToServer::Repaired { entity } if entity == car.id.get()));
    assert!(shop.calls.is_empty(), "not broken again: {:?}", shop.calls);
    // No answer: at the next check it is broken again, as anywhere else.
    let later = now + KEEP_EVERY * 3;
    assert!(later >= now + KEEP_EVERY * 2 + ANSWER_WAIT);
    let told = conditions.step(&mut shop, &[car], later);
    assert!(told.is_empty());
    assert_eq!(shop.calls, ["break 1 1/0/0 protected"]);
}

#[test]
fn the_answer_is_the_views_repair_count() {
    let now = Instant::now();
    let car = at_the_station();
    let (mut conditions, mut shop) = repaired_by_the_station(car, now);
    conditions.step(&mut shop, &[car], now + KEEP_EVERY * 2);
    // The server mended it: the views have it whole, repaired once more.
    let mended = Car {
        view: parts(0, 0, 0, 1),
        ..car
    };
    conditions.step(&mut shop, &[mended], now + KEEP_EVERY * 2);
    assert_eq!(shop.calls, ["repair 1"]);
    shop.calls.clear();
    let told = conditions.step(&mut shop, &[mended], now + KEEP_EVERY * 4);
    assert!(told.is_empty() && shop.calls.is_empty(), "{:?}", shop.calls);
}

#[test]
fn away_from_a_station_a_mended_copy_is_broken_again_and_nothing_said() {
    let now = Instant::now();
    let car = copy(parts(0b1, 0, 0, 0));
    let (mut conditions, mut shop) = repaired_by_the_station(car, now);
    let told = conditions.step(&mut shop, &[car], now + KEEP_EVERY * 2);
    assert!(told.is_empty());
    assert_eq!(shop.calls, ["break 1 1/0/0 protected"]);
}

#[test]
fn a_whole_car_whose_health_jumps_to_full_is_said_repaired() {
    let now = Instant::now();
    let car = Car {
        serviced: true,
        ..driven(parts(0, 0, 0, 0))
    };
    let (mut conditions, mut shop) = repaired_by_the_station(car, now);
    shop.health.insert(car.guid, (300.0, 600.0));
    assert!(
        conditions
            .step(&mut shop, &[car], now + KEEP_EVERY * 2)
            .is_empty()
    );
    shop.health.insert(car.guid, (FULL_HEALTH, FULL_HEALTH));
    let told = conditions.step(&mut shop, &[car], now + KEEP_EVERY * 3);
    assert_eq!(said(&told), ["repaired"]);
}

#[test]
fn the_service_answers_by_the_clock_and_forgets_away_from_the_station() {
    let now = Instant::now();
    let mut service = Service::default();
    assert_eq!(service.answer(true, (false, None), now), Answer::Usual);
    assert_eq!(service.answer(true, (true, None), now), Answer::Say);
    assert_eq!(service.answer(true, (true, None), now), Answer::Wait);
    let late = now + ANSWER_WAIT;
    assert_eq!(service.answer(true, (true, None), late), Answer::Usual);
    assert_eq!(service.answer(true, (true, None), late), Answer::Say);
    assert_eq!(service.answer(false, (true, None), late), Answer::Usual);
    assert_eq!(service.answer(true, (true, None), late), Answer::Say);
    // A small rise, or one that stops short of full, is no repair.
    let mut health = Service::default();
    assert_eq!(
        health.answer(true, (false, Some((990.0, 990.0))), now),
        Answer::Usual
    );
    let full = Some((FULL_HEALTH, FULL_HEALTH));
    assert_eq!(health.answer(true, (false, full), now), Answer::Usual);
    assert_eq!(
        health.answer(true, (false, Some((200.0, 900.0))), now),
        Answer::Usual
    );
    assert_eq!(
        health.answer(true, (false, Some((800.0, 900.0))), now),
        Answer::Usual
    );
}

#[test]
fn only_an_open_station_beside_the_player_serves() {
    let mut features = Features::default();
    assert!(!open(None, true));
    assert!(!open(Some(&features), true), "gas stations are off");
    features.places.insert("gas_stations".into(), true);
    assert!(!open(Some(&features), true), "an older server");
    features
        .systems
        .insert("vehicle_repair_service".into(), true);
    assert!(open(Some(&features), true));
    assert!(!open(Some(&features), false), "no station's thread runs");
    features
        .systems
        .insert("vehicle_repair_service".into(), false);
    assert!(!open(Some(&features), true));
    assert!(serviced(true, true, None));
    assert!(serviced(true, false, Some(BESIDE)));
    assert!(!serviced(true, false, Some(BESIDE + 1.0)));
    assert!(!serviced(true, false, None));
    assert!(!serviced(false, true, Some(0.0)));
}
