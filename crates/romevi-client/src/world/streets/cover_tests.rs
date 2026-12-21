// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::entity::{Kind, status};

use super::cover::{COPY_WAIT, Cleared, Clearing, Lane, Wait, covered, wait};
use super::ghosts::{
    Around, GHOST_FOR, GHOST_GAP, GHOST_SPEED, KEEP_CLEAR, Kept, Watch, anyone_boarding, kept,
    moving,
};

const SIZE: f32 = 128.0;

fn clearing(lane: Lane, since: Instant, refused: bool) -> Clearing {
    Clearing {
        guid: 0x55,
        lane,
        since,
        riders: Vec::new(),
        refused,
    }
}

#[test]
fn lanes_tell_people_driving_cars_and_parked_cars_apart() {
    assert_eq!(Lane::of(Kind::Ped, status::PARKED), Lane::Walking);
    assert_eq!(Lane::of(Kind::Vehicle, 0), Lane::Driving);
    assert_eq!(Lane::of(Kind::Vehicle, status::PARKED), Lane::Parked);
}

/// A copy covers its own cell and lane only: a parked car does not stand for traffic, nor a car
/// in the next cell for this one.
#[test]
fn a_copy_covers_its_cell_and_its_lane() {
    let cells = covered(
        [
            ([10.0, 10.0, 0.0], Lane::Parked),
            ([200.0, 10.0, 0.0], Lane::Walking),
        ],
        SIZE,
    );
    assert!(cells.contains(&((0, 0), Lane::Parked)));
    assert!(!cells.contains(&((0, 0), Lane::Driving)));
    assert!(cells.contains(&((1, 0), Lane::Walking)));
    assert!(!cells.contains(&((0, 0), Lane::Walking)));
}

/// This game's own waits until a copy of its lane is made in its cell, or for COPY_WAIT; it is
/// forgotten when it went, or when its cell is this game's again (unless the server refused it).
#[test]
fn the_local_one_stays_until_a_copy_stands_for_it() {
    let start = Instant::now();
    let held = clearing(Lane::Driving, start, false);
    let soon = start + Duration::from_secs(1);
    // (gone, in this game's cells, covered)
    assert_eq!(wait(&held, (false, false, false), soon), Wait::Keep);
    assert_eq!(wait(&held, (false, false, true), soon), Wait::Delete);
    assert_eq!(wait(&held, (true, false, true), soon), Wait::Forget);
    assert_eq!(wait(&held, (false, true, true), soon), Wait::Forget);
    assert_eq!(
        wait(&held, (false, false, false), start + COPY_WAIT),
        Wait::Delete,
        "it does not wait for ever"
    );
    let refused = clearing(Lane::Walking, start, true);
    assert_eq!(wait(&refused, (false, true, false), soon), Wait::Keep);
    assert_eq!(wait(&refused, (false, true, true), soon), Wait::Delete);
}

#[test]
fn only_a_real_speed_above_the_threshold_is_moving() {
    assert!(moving(GHOST_SPEED + 0.5));
    assert!(!moving(GHOST_SPEED));
    assert!(!moving(f32::NAN));
    assert!(!moving(f32::INFINITY));
}

/// Each `look`, one second apart from `from` to `to` (seconds after `start`): `cars` seen empty
/// and moving near the player; what went as cars that drive themselves, each deleted at once.
fn looks(watch: &mut Watch, start: Instant, (from, to): (u64, u64), cars: &[u32]) -> Vec<u32> {
    (from..=to)
        .flat_map(|second| {
            let now = start + Duration::from_secs(second);
            for car in cars {
                watch.empty_and_moving(*car, u128::from(*car), now);
            }
            let due = watch.ghosts(now);
            for (handle, _) in &due {
                watch.calm(*handle);
            }
            due
        })
        .map(|(handle, _)| handle)
        .collect()
}

/// A due car not dealt with stays due, the longest first; one deleted or kept starts again.
#[test]
fn a_due_car_not_dealt_with_stays_due_the_longest_first() {
    let start = Instant::now();
    let at = |second: u64| start + Duration::from_secs(second);
    let mut watch = Watch::default();
    let seen = |watch: &mut Watch, second: u64, cars: &[u32]| {
        for car in cars {
            watch.empty_and_moving(*car, u128::from(*car), at(second));
        }
        watch
            .ghosts(at(second))
            .into_iter()
            .map(|(handle, _)| handle)
            .collect::<Vec<u32>>()
    };
    for second in 0..2 {
        assert!(seen(&mut watch, second, &[2]).is_empty());
    }
    for second in 2..6 {
        assert!(seen(&mut watch, second, &[1, 2]).is_empty());
    }
    assert_eq!(seen(&mut watch, 6, &[1, 2]), [2]);
    assert_eq!(
        seen(&mut watch, 7, &[1, 2]),
        [2],
        "not dealt with: still due"
    );
    assert_eq!(seen(&mut watch, 8, &[1, 2]), [2, 1], "car 2 is due longest");
    watch.calm(2);
    assert_eq!(seen(&mut watch, 9, &[1, 2]), [1], "car 2 starts again");
}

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

/// Only a plain car nothing holds on to goes; a failed read keeps it.
#[test]
fn only_a_car_nothing_holds_on_to_is_deleted() {
    assert_eq!(kept(&clear()), None);
    let near = Around {
        nearest_person: Some(KEEP_CLEAR + 0.5),
        ..clear()
    };
    assert_eq!(kept(&near), None);
    let cases: [(Change, Kept); 12] = [
        (|a| a.car = None, Kept::NotACar),
        (|a| a.car = Some(false), Kept::NotACar),
        (|a| a.attached = None, Kept::Attached),
        (|a| a.attached = Some(true), Kept::Attached),
        (|a| a.towing = None, Kept::Towing),
        (|a| a.towing = Some(true), Kept::Towing),
        (|a| a.boarding = None, Kept::Boarding),
        (|a| a.boarding = Some(true), Kept::Boarding),
        (|a| a.nearest_person = None, Kept::PersonNear),
        (|a| a.nearest_person = Some(KEEP_CLEAR), Kept::PersonNear),
        (|a| a.nearest_person = Some(1.0), Kept::PersonNear),
        (|a| a.nearest_person = Some(f32::NAN), Kept::PersonNear),
    ];
    for (change, why) in cases {
        let mut around = clear();
        change(&mut around);
        assert_eq!(kept(&around), Some(why));
    }
}

/// Anyone getting into anything near keeps the car; one failed read leaves it unread.
#[test]
fn anyone_boarding_anything_near_keeps_the_car() {
    assert_eq!(anyone_boarding([]), Some(false));
    assert_eq!(anyone_boarding([Some(false), Some(false)]), Some(false));
    assert_eq!(anyone_boarding([Some(false), Some(true)]), Some(true));
    assert_eq!(anyone_boarding([Some(false), None]), None);
    assert_eq!(anyone_boarding([None, Some(true)]), None);
}

/// A car empty and moving near the player for GHOST_FOR in a row goes, once; one that stops, or
/// is not seen for GHOST_GAP, starts again.
#[test]
fn only_a_car_empty_and_moving_long_enough_in_a_row_drives_itself() {
    assert_eq!(GHOST_FOR, Duration::from_secs(6));
    let start = Instant::now();
    let mut watch = Watch::default();
    assert!(looks(&mut watch, start, (0, 3), &[1, 2]).is_empty());
    // Car 2 got a driver (or stopped) at 4: it starts again when it moves empty again.
    watch.calm(2);
    assert!(looks(&mut watch, start, (4, 5), &[1]).is_empty());
    assert_eq!(looks(&mut watch, start, (6, 6), &[1, 2]), [1]);
    assert!(looks(&mut watch, start, (7, 11), &[2]).is_empty());
    assert_eq!(looks(&mut watch, start, (12, 12), &[2]), [2]);
    // A gap longer than GHOST_GAP says nothing of the time between: it starts again.
    let mut watch = Watch::default();
    assert!(looks(&mut watch, start, (0, 4), &[3]).is_empty());
    let after = 4 + GHOST_GAP.as_secs() + 1;
    assert!(looks(&mut watch, start, (after, after + 5), &[3]).is_empty());
    assert_eq!(looks(&mut watch, start, (after + 6, after + 6), &[3]), [3]);
}

/// The log tells of what waited at each power of two of either count, not at every deletion.
#[test]
fn the_log_tells_of_deletions_at_powers_of_two() {
    let before = Cleared {
        by_copy: 3,
        waited: 1,
    };
    let told = |by_copy, waited| Cleared { by_copy, waited }.worth_telling(before);
    assert!(told(4, 1));
    assert!(!told(5, 1));
    assert!(told(3, 2));
    assert!(!told(3, 1), "nothing changed");
}
