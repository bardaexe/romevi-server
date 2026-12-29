// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The copies' broken parts (`super::condition`) over a fake body shop: no game, the clock passed
//! in.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::condition::{VehicleCondition, WINDOWS};
use romevi_session::entity::{ENTITY_BASE, EntityId};
use romevi_session::packet::ToServer;

use super::condition::{
    BodyShop, Car, Conditions, KEEP_EVERY, KEEPS_TRIED, READ_DRIVEN_EVERY, READ_OTHERS_EVERY,
    READS_A_FRAME, REPORT_AGAIN, SETTLE,
};

const MODEL: u64 = 0xCAFE;
/// The windows the fake game's model does not have.
const LACKING: u16 = 0b1100_0000_0000;

/// A game whose copies have the parts the test (or a call) broke.
#[derive(Default)]
pub(super) struct Fake {
    /// By game entity, the parts broken in it.
    pub(super) broken: BTreeMap<u128, VehicleCondition>,
    pub(super) calls: Vec<String>,
    /// The cars whose doors were asked for, one entry a reading (door 0).
    read: Vec<u128>,
    /// Breaking changes nothing (a part the copy does not take).
    stubborn: bool,
    /// The parts the model lacks that read broken on every car, beside [`LACKING`], and which
    /// the game counts among its windows (so it never says all are whole).
    lacks: VehicleCondition,
    /// The cars whose windows were asked about as a whole.
    looked: Vec<u128>,
    /// By game entity, its engine and body health; none: the game does not say.
    pub(super) health: BTreeMap<u128, (f32, f32)>,
}

impl Fake {
    fn of(&self, car: u128) -> VehicleCondition {
        let broken = self.broken.get(&car).copied().unwrap_or_default();
        broken.with(&self.lacks)
    }
}

impl BodyShop for Fake {
    fn door_off(&mut self, car: u128, door: u8) -> Option<bool> {
        if door == 0 {
            self.read.push(car);
        }
        Some(self.of(car).doors_off & (1 << door) != 0)
    }
    fn any_tyre_burst(&mut self, car: u128) -> Option<bool> {
        Some(self.of(car).tyres_burst != 0)
    }
    fn tyre_burst(&mut self, car: u128, wheel: u8) -> Option<bool> {
        Some(self.of(car).tyres_burst & (1 << wheel) != 0)
    }
    fn every_window_whole(&mut self, car: u128) -> Option<bool> {
        self.looked.push(car);
        Some(self.of(car).windows_gone & !LACKING == 0)
    }
    fn window_intact(&mut self, car: u128, window: u8) -> Option<bool> {
        assert!(window < WINDOWS);
        Some((self.of(car).windows_gone | LACKING) & (1 << window) == 0)
    }
    fn break_parts(&mut self, car: u128, parts: &VehicleCondition, protected: bool) {
        self.calls.push(format!(
            "break {car} {:b}/{:b}/{:b}{}",
            parts.doors_off,
            parts.tyres_burst,
            parts.windows_gone,
            if protected { " protected" } else { "" }
        ));
        if !self.stubborn {
            let now = self.of(car).with(parts);
            self.broken.insert(car, now);
        }
    }
    fn repair(&mut self, car: u128) {
        self.calls.push(format!("repair {car}"));
        self.broken.remove(&car);
    }
    fn health(&mut self, car: u128) -> Option<(f32, f32)> {
        self.health.get(&car).copied()
    }
}

pub(super) fn parts(
    doors_off: u32,
    tyres_burst: u8,
    windows_gone: u16,
    repairs: u8,
) -> VehicleCondition {
    VehicleCondition {
        doors_off,
        tyres_burst,
        windows_gone,
        repairs,
    }
}

fn id(n: u32) -> EntityId {
    EntityId::new(u64::from(ENTITY_BASE + n)).unwrap()
}

/// The copy of the first car, as game entity 1, that another game simulates.
pub(super) fn copy(view: VehicleCondition) -> Car {
    Car {
        id: id(1),
        guid: 1,
        model: MODEL,
        view,
        simulating: false,
        protected: true,
        driven: false,
        wrecked: false,
        bones: true,
        // Every door: the tests that name doors use those they need.
        doors: u32::MAX,
        serviced: false,
    }
}

/// The car this game simulates, with the local player in it.
pub(super) fn driven(view: VehicleCondition) -> Car {
    Car {
        simulating: true,
        protected: false,
        driven: true,
        ..copy(view)
    }
}

fn said(told: &[ToServer]) -> Vec<VehicleCondition> {
    told.iter()
        .map(|packet| match packet {
            ToServer::Condition {
                doors,
                tyres,
                windows,
                repairs,
                ..
            } => parts(*doors, *tyres, *windows, *repairs),
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn first_sight_breaks_and_only_more_parts_follow() {
    let now = Instant::now();
    let (mut conditions, mut shop) = (Conditions::default(), Fake::default());
    // Repaired often before this game saw it: no repair on first sight.
    conditions.step(&mut shop, &[copy(parts(0b1, 0, 0, 7))], now);
    conditions.step(&mut shop, &[copy(parts(0b1, 0, 0, 7))], now);
    conditions.step(&mut shop, &[copy(parts(0b11, 0b1, 0, 7))], now);
    assert_eq!(
        shop.calls,
        ["break 1 1/0/0 protected", "break 1 10/1/0 protected"]
    );
    // Another copy of the same vehicle starts over; a wreck is left alone.
    let again = Car {
        guid: 2,
        ..copy(parts(0b1, 0, 0, 7))
    };
    let wreck = Car {
        guid: 3,
        wrecked: true,
        ..again
    };
    shop.calls.clear();
    conditions.step(&mut shop, &[again], now);
    conditions.step(&mut shop, &[wreck], now);
    assert_eq!(shop.calls, ["break 2 1/0/0 protected"]);
}

#[test]
fn a_car_whose_model_has_no_bones_yet_is_left_until_it_has() {
    let now = Instant::now();
    let (mut conditions, mut shop) = (Conditions::default(), Fake::default());
    let loaded = driven(parts(0b1, 0, 0b10, 0));
    let waiting = Car {
        bones: false,
        ..loaded
    };
    conditions.step(&mut shop, &[waiting], now);
    conditions.step(&mut shop, &[waiting], now + KEEP_EVERY * 2);
    assert!(shop.calls.is_empty(), "nothing broken: {:?}", shop.calls);
    assert!(
        shop.read.is_empty() && shop.looked.is_empty(),
        "nothing read"
    );
    conditions.step(&mut shop, &[loaded], now + KEEP_EVERY * 3);
    assert_eq!(shop.calls, ["break 1 1/0/10"]);
}

/// The owner's rule: the car this game drives gets a server's change on it as it is, part by
/// part ([`BodyShop`] has no way to place it or stop it).
#[test]
fn another_repair_count_repairs_the_driven_car_where_it_is() {
    let now = Instant::now();
    let (mut conditions, mut shop) = (Conditions::default(), Fake::default());
    conditions.step(&mut shop, &[driven(parts(0b11, 0, 0, 0))], now);
    shop.calls.clear();
    conditions.step(&mut shop, &[driven(parts(0b1, 0, 0, 1))], now);
    assert_eq!(shop.calls, ["repair 1", "break 1 1/0/0"]);
    // Once: the same view again changes nothing.
    shop.calls.clear();
    conditions.step(&mut shop, &[driven(parts(0b1, 0, 0, 1))], now + SETTLE);
    assert!(shop.calls.is_empty());
}

#[test]
fn a_copy_the_game_repaired_is_broken_again() {
    let now = Instant::now();
    let (mut conditions, mut shop) = (Conditions::default(), Fake::default());
    let view = copy(parts(0b1, 0b10, 0b100, 0));
    conditions.step(&mut shop, &[view], now);
    shop.broken.clear();
    shop.calls.clear();
    conditions.step(&mut shop, &[view], now + SETTLE);
    assert!(shop.calls.is_empty(), "not before its check");
    conditions.step(&mut shop, &[view], now + KEEP_EVERY * 2);
    assert_eq!(shop.calls, ["break 1 1/10/100 protected"]);
}

#[test]
fn a_part_a_copy_does_not_take_is_left_after_some_checks() {
    let start = Instant::now();
    let (mut conditions, mut shop) = (Conditions::default(), Fake::default());
    shop.stubborn = true;
    let view = copy(parts(0b10_0000, 0, 0, 0));
    for n in 0..20 {
        conditions.step(&mut shop, &[view], start + KEEP_EVERY * 2 * n);
    }
    // First sight, then each check until it is left.
    assert_eq!(shop.calls.len(), 1 + usize::from(KEEPS_TRIED));
}

#[test]
fn a_part_broken_here_is_said_until_the_views_have_it() {
    let start = Instant::now();
    let (mut conditions, mut shop) = (Conditions::default(), Fake::default());
    let whole = driven(parts(0, 0, 0, 3));
    assert!(conditions.step(&mut shop, &[whole], start).is_empty());
    shop.broken.insert(1, parts(0b1, 0b1, 0b1, 0));
    let broken = parts(0b1, 0b1, 0b1, 3);
    let mut now = start + READ_DRIVEN_EVERY;
    let told = conditions.step(&mut shop, &[whole], now);
    assert_eq!(said(&told), [broken]);
    // Not again within a while, then again.
    now += READ_DRIVEN_EVERY;
    assert!(conditions.step(&mut shop, &[whole], now).is_empty());
    now += REPORT_AGAIN;
    let told = conditions.step(&mut shop, &[whole], now);
    assert_eq!(said(&told), [broken]);
    // The views have it: nothing to say, and nothing is broken a second time.
    now += REPORT_AGAIN;
    let told = conditions.step(&mut shop, &[driven(broken)], now);
    assert!(told.is_empty() && shop.calls.is_empty());
}

#[test]
fn a_car_just_changed_or_another_game_s_is_not_read() {
    let start = Instant::now();
    let (mut conditions, mut shop) = (Conditions::default(), Fake::default());
    let view = driven(parts(0b1, 0, 0, 0));
    conditions.step(&mut shop, &[view], start);
    shop.broken.insert(1, parts(0b11, 0, 0, 0));
    let early = conditions.step(&mut shop, &[view], start + SETTLE / 2);
    assert!(early.is_empty());
    let told = conditions.step(&mut shop, &[view], start + SETTLE);
    assert_eq!(said(&told), [parts(0b11, 0, 0, 0)]);
    let theirs = copy(parts(0b1, 0, 0, 0));
    let told = conditions.step(&mut shop, &[theirs], start + READ_OTHERS_EVERY * 2);
    assert!(told.is_empty());
}

#[test]
fn windows_are_said_only_for_a_model_seen_whole() {
    let start = Instant::now();
    let (mut conditions, mut shop) = (Conditions::default(), Fake::default());
    // First seen with a window gone: the model is not learnt, and only the door is said.
    shop.broken.insert(1, parts(0b1, 0, 0b1, 0));
    let first = driven(parts(0, 0, 0, 0));
    let told = conditions.step(&mut shop, &[first], start);
    assert_eq!(said(&told), [parts(0b1, 0, 0, 0)]);
    // Another car of the model, whole: learnt, without the windows the model lacks.
    let other = Car {
        id: id(2),
        guid: 2,
        ..copy(parts(0, 0, 0, 0))
    };
    let told = conditions.step(&mut shop, &[first, other], start + REPORT_AGAIN);
    assert_eq!(said(&told), [parts(0b1, 0, 0b1, 0)]);
}

/// A game that never says all windows are whole, and a wheel the model lacks that reads burst: a
/// repair made here shows which parts are not there to break.
#[test]
fn what_reads_broken_after_a_repair_is_a_part_the_model_lacks() {
    let start = Instant::now();
    let (mut conditions, mut shop) = (Conditions::default(), Fake::default());
    shop.lacks = parts(0, 0b10_0000, 0b10_0000, 0);
    conditions.step(&mut shop, &[driven(parts(0b1, 0, 0, 0))], start);
    let whole = driven(parts(0, 0, 0, 1));
    conditions.step(&mut shop, &[whole], start + SETTLE);
    let mut now = start + SETTLE * 2;
    assert!(conditions.step(&mut shop, &[whole], now).is_empty());
    // What breaks afterwards is said, without the parts it lacks.
    shop.broken.insert(1, parts(0, 0b1, 0b1, 0));
    now += READ_DRIVEN_EVERY;
    let told = conditions.step(&mut shop, &[whole], now);
    assert_eq!(said(&told), [parts(0, 0b1, 0b1, 1)]);
}

/// A part taken for one the model lacks that reads whole once is there after all.
#[test]
fn a_part_that_reads_whole_is_one_the_model_has() {
    let start = Instant::now();
    let (mut conditions, mut shop) = (Conditions::default(), Fake::default());
    conditions.step(&mut shop, &[driven(parts(0b1, 0, 0, 0))], start);
    let whole = driven(parts(0, 0, 0, 1));
    conditions.step(&mut shop, &[whole], start + SETTLE);
    // A door torn off right after the repair is taken for one the model lacks.
    shop.broken.insert(1, parts(0b10, 0, 0, 0));
    let mut now = start + SETTLE * 2;
    assert!(conditions.step(&mut shop, &[whole], now).is_empty());
    shop.broken.clear();
    now += READ_DRIVEN_EVERY;
    assert!(conditions.step(&mut shop, &[whole], now).is_empty());
    shop.broken.insert(1, parts(0b10, 0, 0, 0));
    now += READ_DRIVEN_EVERY;
    let told = conditions.step(&mut shop, &[whole], now);
    assert_eq!(said(&told), [parts(0b10, 0, 0, 1)]);
}

#[test]
fn a_street_of_cars_is_read_a_few_a_frame_in_turn() {
    let start = Instant::now();
    let (mut conditions, mut shop) = (Conditions::default(), Fake::default());
    let count = READS_A_FRAME as u32 * 2 + 1;
    let cars: Vec<Car> = (1..=count)
        .map(|n| Car {
            id: id(n),
            guid: u128::from(n),
            simulating: true,
            ..copy(parts(0, 0, 0, 0))
        })
        .collect();
    for frame in 1..=3 {
        conditions.step(&mut shop, &cars, start + Duration::from_millis(frame));
        let expected = (READS_A_FRAME * frame as usize).min(cars.len());
        assert_eq!(shop.read.len(), expected);
    }
    let in_turn: Vec<u128> = (1..=u128::from(count)).collect();
    assert_eq!(shop.read, in_turn);
}

#[test]
fn another_server_s_car_of_the_same_number_starts_over() {
    let (mut conditions, mut game) = (Conditions::default(), Fake::default());
    let now = Instant::now();
    let car = copy(parts(1, 0, 0, 0));
    conditions.step(&mut game, &[car], now);
    assert!(conditions.holds());
    let broken = game.calls.len();
    conditions.leave();
    assert!(!conditions.holds(), "nothing of the server left is kept");
    // The next server's car has the number and the game entity of the last one's, and is whole
    // in the game: its parts are broken as at first sight.
    game.broken.clear();
    conditions.step(&mut game, &[car], now);
    assert_eq!(game.calls.len(), broken + 1);
    assert_eq!(game.of(1).doors_off, 1);
}

/// A truck's rear door, door 31 among the doors: broken and said like the others. A door the copy
/// does not have is never broken, read nor said, though the views have it off.
#[test]
fn only_the_doors_a_copy_has_are_broken_read_and_said() {
    let now = Instant::now();
    let (mut conditions, mut shop) = (Conditions::default(), Fake::default());
    let (rear, last) = (1 << 7, 1 << 31);
    let truck = Car {
        doors: 0b11_1111 | rear,
        ..driven(parts(rear | last, 0, 0, 0))
    };
    conditions.step(&mut shop, &[truck], now);
    assert_eq!(shop.calls, ["break 1 10000000/0/0"]);
    // A whole truck whose door 31 reads off in the game: the copy does not have it, so it is not
    // said.
    let whole = Car {
        id: id(2),
        guid: 2,
        ..Car {
            view: parts(0, 0, 0, 0),
            ..truck
        }
    };
    shop.broken.insert(2, parts(last, 0, 0, 0));
    let later = now + READ_DRIVEN_EVERY + SETTLE;
    conditions.step(&mut shop, &[whole], now);
    assert!(said(&conditions.step(&mut shop, &[whole], later)).is_empty());
    // A van that has door 31: torn off there, it is said.
    let van = Car {
        doors: last,
        ..driven(parts(0, 0, 0, 0))
    };
    let (mut conditions, mut shop) = (Conditions::default(), Fake::default());
    conditions.step(&mut shop, &[van], now);
    shop.broken.insert(1, parts(last, 0, 0, 0));
    assert_eq!(
        said(&conditions.step(&mut shop, &[van], later)),
        [parts(last, 0, 0, 0)]
    );
}

/// A car whose list of doors is not there yet: its torn off door is broken as soon as it is, and a
/// motorbike, which never has one, is not told of doors again and again.
#[test]
fn a_door_is_broken_once_the_copy_s_list_of_doors_is_there() {
    let now = Instant::now();
    let (mut conditions, mut shop) = (Conditions::default(), Fake::default());
    let rear = 1 << 7;
    let far = Car {
        doors: 0,
        ..copy(parts(rear, 0, 0, 0))
    };
    conditions.step(&mut shop, &[far], now);
    conditions.step(&mut shop, &[far], now);
    assert!(shop.calls.is_empty());
    conditions.step(&mut shop, &[Car { doors: rear, ..far }], now);
    assert_eq!(shop.calls, ["break 1 10000000/0/0 protected"]);
    conditions.step(&mut shop, &[Car { doors: rear, ..far }], now);
    assert_eq!(shop.calls.len(), 1);
}
