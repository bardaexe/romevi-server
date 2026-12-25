// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The car alarms' decisions (`super::alarm`) over a fake siren.

use std::time::{Duration, Instant};

use romevi_session::entity::{EntityId, status};
use romevi_session::packet::ToServer;

use super::alarm::{
    ALARM_EVERY, Alarms, CLAIM_TRIES, Car, Means, PULSE_LASTS, PULSE_ON, PULSE_PERIOD,
    REPORT_AGAIN, SETTLE, START_GRACE, Siren, pulsing, shown_flags,
};

const GUID: u128 = 0xCA5;
const NEW_GUID: u128 = 0xCA6;

/// What the game would do: whether the copy sounds, and what was called.
#[derive(Default)]
struct Fake {
    sounding: bool,
    reads: usize,
    starts: usize,
    stops: usize,
    pulses: Vec<bool>,
}

impl Siren for Fake {
    fn sounding(&mut self, _: u128) -> bool {
        self.reads += 1;
        self.sounding
    }
    fn start(&mut self, _: u128) {
        self.starts += 1;
    }
    fn stop(&mut self, _: u128) {
        self.stops += 1;
    }
    fn pulse(&mut self, _: u128, on: bool) {
        self.pulses.push(on);
    }
}

fn id() -> EntityId {
    EntityId::new(u64::from(romevi_session::entity::ENTITY_BASE) + 1).unwrap()
}

fn car(on: bool, simulating: bool) -> Car {
    Car {
        id: id(),
        guid: GUID,
        on,
        simulating,
        wrecked: false,
    }
}

fn said(on: bool) -> ToServer {
    ToServer::Alarm {
        entity: id().get(),
        on,
    }
}

/// One look of the game's own alarm at `now`.
fn look(alarms: &mut Alarms, fake: &mut Fake, car: Car, now: Instant) -> Vec<ToServer> {
    alarms.step(Means::GameAlarm, fake, &[car], now).0
}

#[test]
fn the_view_turning_on_starts_a_silent_copy_once_and_not_a_sounding_one() {
    let start = Instant::now();
    let (mut alarms, mut fake) = (Alarms::default(), Fake::default());
    assert!(look(&mut alarms, &mut fake, car(false, false), start).is_empty());
    look(
        &mut alarms,
        &mut fake,
        car(true, false),
        start + ALARM_EVERY,
    );
    assert_eq!(fake.starts, 1);
    fake.sounding = true;
    look(
        &mut alarms,
        &mut fake,
        car(true, false),
        start + ALARM_EVERY * 2,
    );
    assert_eq!(fake.starts, 1);
    // Another car first seen on and already sounding is not started.
    let (mut other, mut sounding) = (Alarms::default(), Fake::default());
    sounding.sounding = true;
    assert!(look(&mut other, &mut sounding, car(true, false), start).is_empty());
    assert_eq!(sounding.starts, 0);
}

#[test]
fn the_view_turning_off_stops_only_a_sounding_copy_and_a_failed_stop_says_nothing() {
    let start = Instant::now();
    let (mut alarms, mut fake) = (Alarms::default(), Fake::default());
    look(&mut alarms, &mut fake, car(true, false), start);
    look(
        &mut alarms,
        &mut fake,
        car(false, false),
        start + ALARM_EVERY,
    );
    assert_eq!(fake.stops, 0, "a silent copy is left alone");
    look(
        &mut alarms,
        &mut fake,
        car(true, false),
        start + ALARM_EVERY * 2,
    );
    fake.sounding = true;
    look(
        &mut alarms,
        &mut fake,
        car(true, false),
        start + ALARM_EVERY * 3,
    );
    look(
        &mut alarms,
        &mut fake,
        car(false, false),
        start + ALARM_EVERY * 4,
    );
    assert_eq!(fake.stops, 1);
    // It sounds on: not a new rise, never said.
    for step in 5..40 {
        let now = start + ALARM_EVERY * step;
        assert!(look(&mut alarms, &mut fake, car(false, false), now).is_empty());
    }
    assert_eq!(fake.stops, 1);
}

#[test]
fn a_rise_with_the_view_off_is_said_and_said_again_a_few_times() {
    let start = Instant::now();
    let (mut alarms, mut fake) = (Alarms::default(), Fake::default());
    look(&mut alarms, &mut fake, car(false, false), start);
    fake.sounding = true;
    let mut now = start + ALARM_EVERY;
    assert_eq!(
        look(&mut alarms, &mut fake, car(false, false), now),
        [said(true)]
    );
    let mut told = 1;
    for _ in 0..40 {
        now += ALARM_EVERY;
        told += look(&mut alarms, &mut fake, car(false, false), now).len();
    }
    assert_eq!(told, usize::from(CLAIM_TRIES));
    // The views follow: nothing more, and nothing started.
    now += REPORT_AGAIN;
    assert!(look(&mut alarms, &mut fake, car(true, false), now).is_empty());
    assert_eq!(fake.starts, 0);
}

#[test]
fn a_first_look_that_sounds_is_a_rise() {
    let start = Instant::now();
    let (mut alarms, mut fake) = (Alarms::default(), Fake::default());
    fake.sounding = true;
    assert_eq!(
        look(&mut alarms, &mut fake, car(false, false), start),
        [said(true)]
    );
}

#[test]
fn a_rise_within_the_settle_of_this_game_s_own_write_is_not_said() {
    let start = Instant::now();
    let (mut alarms, mut fake) = (Alarms::default(), Fake::default());
    look(&mut alarms, &mut fake, car(false, false), start);
    // Started for the views, which then turn off before the copy sounds.
    look(
        &mut alarms,
        &mut fake,
        car(true, false),
        start + ALARM_EVERY,
    );
    look(
        &mut alarms,
        &mut fake,
        car(false, false),
        start + ALARM_EVERY * 2,
    );
    fake.sounding = true;
    let soon = start + ALARM_EVERY * 3;
    assert!(soon < start + ALARM_EVERY + SETTLE);
    assert!(look(&mut alarms, &mut fake, car(false, false), soon).is_empty());
}

#[test]
fn the_simulator_says_off_when_its_copy_falls_silent_or_never_sounded() {
    let start = Instant::now();
    let (mut alarms, mut fake) = (Alarms::default(), Fake::default());
    fake.sounding = true;
    look(&mut alarms, &mut fake, car(true, true), start);
    fake.sounding = false;
    let fell = start + ALARM_EVERY;
    assert_eq!(
        look(&mut alarms, &mut fake, car(true, true), fell),
        [said(false)]
    );
    // A start that never sounds: said after the grace.
    let (mut other, mut silent) = (Alarms::default(), Fake::default());
    look(&mut other, &mut silent, car(true, true), start);
    assert_eq!(silent.starts, 1);
    let early = start + START_GRACE - ALARM_EVERY;
    assert!(look(&mut other, &mut silent, car(true, true), early).is_empty());
    let late = start + START_GRACE;
    assert_eq!(
        look(&mut other, &mut silent, car(true, true), late),
        [said(false)]
    );
}

#[test]
fn a_game_that_does_not_simulate_the_car_says_nothing_of_a_fall() {
    let start = Instant::now();
    let (mut alarms, mut fake) = (Alarms::default(), Fake::default());
    fake.sounding = true;
    look(&mut alarms, &mut fake, car(true, false), start);
    fake.sounding = false;
    for step in 1..20 {
        let now = start + ALARM_EVERY * step;
        assert!(look(&mut alarms, &mut fake, car(true, false), now).is_empty());
    }
}

#[test]
fn a_new_copy_starts_over_and_a_copy_let_go_is_quieted() {
    let start = Instant::now();
    let (mut alarms, mut fake) = (Alarms::default(), Fake::default());
    look(&mut alarms, &mut fake, car(true, false), start);
    fake.sounding = true;
    look(
        &mut alarms,
        &mut fake,
        car(true, false),
        start + ALARM_EVERY,
    );
    let remade = Car {
        guid: NEW_GUID,
        ..car(true, false)
    };
    fake.sounding = false;
    let (_, quiet) = alarms.step(
        Means::GameAlarm,
        &mut fake,
        &[remade],
        start + ALARM_EVERY * 2,
    );
    assert_eq!(quiet, [GUID]);
    assert_eq!(fake.starts, 2, "the new copy is started as first seen on");
    let (_, quiet) = alarms.step(Means::GameAlarm, &mut fake, &[], start + ALARM_EVERY * 3);
    assert!(quiet.is_empty(), "the new copy never sounded");
}

#[test]
fn a_wreck_is_stopped_and_says_nothing() {
    let start = Instant::now();
    let (mut alarms, mut fake) = (Alarms::default(), Fake::default());
    fake.sounding = true;
    look(&mut alarms, &mut fake, car(true, true), start);
    let wreck = Car {
        wrecked: true,
        ..car(true, true)
    };
    assert!(look(&mut alarms, &mut fake, wreck, start + ALARM_EVERY).is_empty());
    assert_eq!(fake.stops, 1);
    for step in 2..20 {
        assert!(look(&mut alarms, &mut fake, wreck, start + ALARM_EVERY * step).is_empty());
    }
    assert_eq!(fake.stops, 1);
}

#[test]
fn the_game_s_alarm_is_looked_at_every_quarter_second() {
    let start = Instant::now();
    let (mut alarms, mut fake) = (Alarms::default(), Fake::default());
    look(&mut alarms, &mut fake, car(false, false), start);
    look(
        &mut alarms,
        &mut fake,
        car(false, false),
        start + ALARM_EVERY / 2,
    );
    assert_eq!(fake.reads, 1);
    look(
        &mut alarms,
        &mut fake,
        car(false, false),
        start + ALARM_EVERY,
    );
    assert_eq!(fake.reads, 2);
}

#[test]
fn horn_and_hazards_never_use_the_game_s_alarm_and_the_simulator_ends_it() {
    let start = Instant::now();
    let (mut alarms, mut fake) = (Alarms::default(), Fake::default());
    let step = Duration::from_millis(50);
    let mut now = start;
    let mut told = Vec::new();
    while now <= start + PULSE_LASTS + REPORT_AGAIN {
        let (said, _) = alarms.step(Means::HornAndHazards, &mut fake, &[car(true, true)], now);
        told.extend(said);
        now += step;
    }
    assert_eq!((fake.reads, fake.starts, fake.stops), (0, 0, 0));
    assert_eq!(fake.pulses.first(), Some(&true));
    assert!(fake.pulses.windows(2).all(|pair| pair[0] != pair[1]));
    assert!(fake.pulses.len() > 2);
    assert_eq!(told.first(), Some(&said(false)));
    // The views end it: the pulse goes out.
    alarms.step(Means::HornAndHazards, &mut fake, &[car(false, true)], now);
    assert_eq!(fake.pulses.last(), Some(&false));
    // A copy another game simulates pulses through what it shows, not here.
    let (mut other, mut copy) = (Alarms::default(), Fake::default());
    other.step(Means::HornAndHazards, &mut copy, &[car(true, false)], start);
    assert!(copy.pulses.is_empty());
}

#[test]
fn a_pulse_is_on_for_its_first_part_of_each_period() {
    let start = Instant::now();
    assert!(pulsing(start, start));
    assert!(pulsing(start, start + PULSE_ON - Duration::from_millis(1)));
    assert!(!pulsing(start, start + PULSE_ON));
    assert!(pulsing(start, start + PULSE_PERIOD));
}

#[test]
fn the_shown_flags_carry_the_pulse_only_with_horn_and_hazards_and_the_alarm_on() {
    let driver = status::LIGHTS | status::INDICATOR_LEFT;
    let pulsed = shown_flags(Means::HornAndHazards, driver, true, true);
    assert_eq!(pulsed, status::LIGHTS | status::HAZARD | status::HORN);
    let between = shown_flags(Means::HornAndHazards, driver | status::HORN, true, false);
    assert_eq!(between, status::LIGHTS);
    assert_eq!(
        shown_flags(Means::HornAndHazards, driver, false, true),
        driver
    );
    assert_eq!(shown_flags(Means::GameAlarm, driver, true, true), driver);
}
