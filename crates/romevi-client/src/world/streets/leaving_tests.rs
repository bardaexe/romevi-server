// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::entity::Kind;

use super::ghosts::{Around, KEEP_CLEAR, Kept, kept};
use super::leaving::{CLEAR_WAIT, Leaving, Need, TELL_STUCK, Told, holds, leave, order, tell};
use super::state::Streets;

/// Nothing holding on to a car: every read said so.
fn clear() -> Around {
    Around {
        car: Some(true),
        attached: Some(false),
        towing: Some(false),
        boarding: Some(false),
        nearest_person: Some(f32::INFINITY),
    }
}

/// One read changed from [`clear`].
type Change = fn(&mut Around);

/// Every read changed one way or another, the failed reads included.
const CHANGES: [Change; 12] = [
    |a| a.car = None,
    |a| a.car = Some(false),
    |a| a.attached = None,
    |a| a.attached = Some(true),
    |a| a.towing = None,
    |a| a.towing = Some(true),
    |a| a.boarding = None,
    |a| a.boarding = Some(true),
    |a| a.nearest_person = None,
    |a| a.nearest_person = Some(KEEP_CLEAR),
    |a| a.nearest_person = Some(1.0),
    |a| a.nearest_person = Some(f32::NAN),
];

fn changed(change: Change) -> Around {
    let mut around = clear();
    change(&mut around);
    around
}

/// A car that may stay is held exactly as a car that drives itself always was, however long.
#[test]
fn one_that_may_stay_is_held_as_before() {
    for waited in [Duration::ZERO, CLEAR_WAIT, TELL_STUCK] {
        assert_eq!(holds(&clear(), Need::MayStay, waited), None);
        for change in CHANGES {
            let around = changed(change);
            assert_eq!(holds(&around, Need::MayStay, waited), kept(&around));
        }
    }
}

/// A car that must go goes whatever its kind: a bike or a van is no plain car.
#[test]
fn one_that_must_go_goes_whatever_its_kind() {
    for car in [None, Some(false)] {
        let around = Around { car, ..clear() };
        assert_eq!(holds(&around, Need::MustGo, Duration::ZERO), None);
    }
}

/// What hangs on it, what it hangs on and anyone boarding near hold a car that must go for as
/// long as they last, a failed read too.
#[test]
fn one_that_must_go_is_held_while_anything_holds_on_to_it() {
    let cases: [(Change, Kept); 6] = [
        (|a| a.attached = None, Kept::Attached),
        (|a| a.attached = Some(true), Kept::Attached),
        (|a| a.towing = None, Kept::Towing),
        (|a| a.towing = Some(true), Kept::Towing),
        (|a| a.boarding = None, Kept::Boarding),
        (|a| a.boarding = Some(true), Kept::Boarding),
    ];
    for (change, why) in cases {
        for waited in [Duration::ZERO, CLEAR_WAIT, TELL_STUCK] {
            assert_eq!(holds(&changed(change), Need::MustGo, waited), Some(why));
        }
    }
}

/// Someone close holds a car that must go only until it has waited CLEAR_WAIT.
#[test]
fn someone_close_holds_one_that_must_go_only_for_a_while() {
    let close = [Some(KEEP_CLEAR), Some(1.0), Some(f32::NAN), None];
    for nearest_person in close {
        let around = Around {
            nearest_person,
            ..clear()
        };
        let before = CLEAR_WAIT - Duration::from_millis(1);
        assert_eq!(holds(&around, Need::MustGo, before), Some(Kept::PersonNear));
        assert_eq!(holds(&around, Need::MustGo, CLEAR_WAIT), None);
    }
}

/// Those that must go come first, then the oldest; queuing one again keeps its time.
#[test]
fn those_that_must_go_come_first_then_the_oldest() {
    let start = Instant::now();
    let at = |second: u64| start + Duration::from_secs(second);
    let one = |need: Need, second: u64| Leaving::new(0x55, Kind::Vehicle, need, at(second));
    let mut streets = Streets::default();
    leave(&mut streets, 1, one(Need::MayStay, 0));
    leave(&mut streets, 2, one(Need::MustGo, 3));
    leave(&mut streets, 3, one(Need::MustGo, 1));
    leave(&mut streets, 4, one(Need::MayStay, 2));
    leave(&mut streets, 3, one(Need::MustGo, 5));
    assert_eq!(order(&streets.leaving), [3, 2, 1, 4]);
    assert_eq!(streets.leaving[&3].since, at(1), "queued again: same time");
    assert!(order(&BTreeMap::new()).is_empty());
}

/// A held car is told of once, and once more when it has waited TELL_STUCK.
#[test]
fn a_held_car_is_told_of_once_and_once_more_when_stuck() {
    assert_eq!(tell(Told::Nothing, Duration::ZERO), Some(Told::Held));
    assert_eq!(tell(Told::Nothing, TELL_STUCK), Some(Told::Held));
    assert_eq!(tell(Told::Held, TELL_STUCK - Duration::from_secs(1)), None);
    assert_eq!(tell(Told::Held, TELL_STUCK), Some(Told::Stuck));
    assert_eq!(tell(Told::Stuck, TELL_STUCK * 2), None);
}
