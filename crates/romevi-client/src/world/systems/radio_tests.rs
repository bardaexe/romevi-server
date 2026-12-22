// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The radio's unlocks on a made-up radio: what is opened, and that exactly that is locked again.
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use super::radio::{LISTS_PER_FRAME, Opened, Radio, STATION_COUNTED_WITHIN, SYSTEM};
use super::radio_lists::{LOCKED_LISTS, LOCKED_STATION};

/// A radio: the open lists, the lists it does not have, and its stations, counted at `update`.
#[derive(Default)]
struct Made {
    open: RefCell<BTreeSet<u32>>,
    missing: BTreeSet<u32>,
    station_open: Cell<bool>,
    counted: Cell<i64>,
    calls: Cell<usize>,
}

impl Made {
    const OTHER_STATIONS: i64 = 22;

    fn update(&self) {
        let ours = i64::from(self.station_open.get());
        self.counted.set(Self::OTHER_STATIONS + ours);
    }
}

impl Radio for Made {
    fn list_open(&self, _: u32, list: u32) -> bool {
        self.open.borrow().contains(&list)
    }
    fn set_list(&self, _: u32, list: u32, open: bool) {
        self.calls.set(self.calls.get() + 1);
        if open && !self.missing.contains(&list) {
            self.open.borrow_mut().insert(list);
        } else {
            self.open.borrow_mut().remove(&list);
        }
    }
    fn stations(&self) -> i64 {
        self.counted.get()
    }
    fn set_station(&self, station: u32, open: bool) {
        assert_eq!(station, LOCKED_STATION);
        self.station_open.set(open);
    }
}

/// Frames until the opening says it is done; its line.
fn opened(state: &mut Opened, radio: &Made, start: Instant) -> String {
    for frame in 0..1000u32 {
        let calls = radio.calls.get();
        let now = start + Duration::from_millis(100) * frame;
        if let Some(line) = state.open(radio, now) {
            return line;
        }
        assert!(radio.calls.get() - calls <= LISTS_PER_FRAME);
        radio.update();
    }
    panic!("the opening never ends");
}

fn locked_again(state: &mut Opened, radio: &Made) {
    let start = Instant::now();
    for frame in 0..1000u32 {
        if !state.any() {
            return;
        }
        state.give_back(radio, start + Duration::from_millis(100) * frame);
        radio.update();
    }
    panic!("the giving back never ends");
}

#[test]
fn everything_locked_is_opened_and_exactly_that_is_locked_again() {
    let radio = Made::default();
    radio.update();
    // One list was open before, and one is not in this game.
    let (before, missing) = (LOCKED_LISTS[3].1, LOCKED_LISTS[9].1);
    radio.open.borrow_mut().insert(before);
    let radio = Made {
        missing: BTreeSet::from([missing]),
        ..radio
    };
    let mut state = Opened::default();
    let line = opened(&mut state, &radio, Instant::now());
    let ours = LOCKED_LISTS.len() - 2;
    assert!(
        line.contains(&format!(
            "{ours} of {} track lists and 1 station",
            LOCKED_LISTS.len()
        )),
        "{line}"
    );
    assert_eq!(radio.open.borrow().len(), ours + 1);
    assert!(radio.station_open.get() && state.any());
    // Settled: nothing more is asked or said.
    let calls = radio.calls.get();
    assert_eq!(state.open(&radio, Instant::now()), None);
    assert_eq!(radio.calls.get(), calls);
    locked_again(&mut state, &radio);
    assert_eq!(*radio.open.borrow(), BTreeSet::from([before]));
    assert!(!radio.station_open.get());
    // On again: opened again.
    opened(&mut state, &radio, Instant::now());
    assert_eq!(radio.open.borrow().len(), ours + 1);
}

#[test]
fn a_station_that_was_open_before_stays_open() {
    let radio = Made::default();
    radio.station_open.set(true);
    radio.update();
    let mut state = Opened::default();
    let start = Instant::now();
    let line = opened(&mut state, &radio, start);
    assert!(line.contains("and 0 station"), "{line}");
    locked_again(&mut state, &radio);
    assert!(radio.station_open.get());
    assert!(STATION_COUNTED_WITHIN > Duration::ZERO);
}

#[test]
fn turned_off_half_way_the_opened_part_is_locked_again() {
    let radio = Made::default();
    radio.update();
    let mut state = Opened::default();
    assert!(!state.any());
    assert_eq!(state.open(&radio, Instant::now()), None);
    assert_eq!(radio.open.borrow().len(), LISTS_PER_FRAME);
    locked_again(&mut state, &radio);
    assert!(radio.open.borrow().is_empty());
}

/// Turned off in the very frame after the station was asked for, before the game counted it.
#[test]
fn a_station_not_counted_yet_is_waited_for() {
    let radio = Made::default();
    radio.update();
    let mut state = Opened::default();
    let now = Instant::now();
    while !radio.station_open.get() {
        assert_eq!(state.open(&radio, now), None);
    }
    for _ in 0..LOCKED_LISTS.len() {
        state.give_back(&radio, now);
    }
    assert!(state.any() && radio.station_open.get());
    radio.update();
    state.give_back(&radio, now);
    assert!(!state.any() && !radio.station_open.get());
}

#[test]
fn each_list_is_named_once_and_the_system_is_on_by_default() {
    let lists: BTreeSet<u32> = LOCKED_LISTS.iter().map(|(_, list)| *list).collect();
    assert_eq!(lists.len(), LOCKED_LISTS.len());
    assert!(LOCKED_LISTS.iter().all(|(station, _)| *station != 0));
    assert!(romevi_session::features::SYSTEMS.contains(&(SYSTEM, true)));
}
