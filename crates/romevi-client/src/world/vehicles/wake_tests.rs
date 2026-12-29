// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::entity::Body;

use super::push::{Seen, Snap};
use super::wake::{
    self, ASLEEP_BESIDE, MOST_TRIES, MOVE_OFF_SPEED, SETTLING, STALL_WINDOW, WAKE_EVERY, Waking,
};

/// A copy at rest facing `degrees` (0: north), as the game gives a rotation.
fn asleep(degrees: f32) -> Seen {
    Seen {
        position: [0.0; 3],
        rotation: [0.0, 0.0, degrees],
        velocity: [0.0; 3],
    }
}

/// The driver's car going `velocity`.
fn driver(velocity: [f32; 3]) -> Body {
    Body {
        velocity,
        ..Body::at([0.0; 3], 0.0)
    }
}

#[test]
fn a_sleeping_copy_is_pushed_along_its_nose_either_way() {
    let north = asleep(0.0);
    assert_eq!(
        wake::speed(&north, &driver([0.0, 7.0, 0.0]), 0.0),
        Some(7.0)
    );
    assert_eq!(
        wake::speed(&north, &driver([0.0, -3.0, 0.0]), 0.0),
        Some(-3.0)
    );
    assert_eq!(
        wake::speed(&north, &driver([7.0, 0.0, 0.0]), 0.0),
        None,
        "across its nose"
    );
    let west = wake::speed(&asleep(90.0), &driver([-8.0, 0.0, 0.0]), 0.0);
    assert!(west.is_some_and(|along| (along - 8.0).abs() < 1e-3));
}

#[test]
fn it_wakes_as_its_driver_sets_off_not_before() {
    let north = asleep(0.0);
    let setting_off = driver([0.0, MOVE_OFF_SPEED, 0.0]);
    assert_eq!(wake::speed(&north, &setting_off, 0.0), Some(MOVE_OFF_SPEED));
    assert_eq!(wake::speed(&north, &driver([0.0, 0.2, 0.0]), 0.0), None);
}

#[test]
fn an_awake_copy_or_a_slowing_driver_is_left_to_the_push() {
    let mut rolling = asleep(0.0);
    rolling.velocity = [0.0, 0.2, 0.0];
    assert_eq!(wake::speed(&rolling, &driver([0.0, 2.0, 0.0]), 0.0), None);
    assert_eq!(
        wake::speed(&asleep(0.0), &driver([0.0, 2.0, 0.0]), 2.5),
        None,
        "braking"
    );
}

#[test]
fn a_new_copy_settles_first_and_is_woken_at_most_every_half_second() {
    let start = Instant::now();
    let at = |seconds: f32| start + Duration::from_secs_f32(seconds);
    let (north, going) = (asleep(0.0), driver([0.0, 2.0, 0.0]));
    let mut waking = Waking::default();
    assert_eq!(waking.step(&north, &going, start), None, "just made");
    let settled = SETTLING.as_secs_f32();
    assert_eq!(waking.step(&north, &going, at(settled)), Some(2.0));
    let soon = settled + WAKE_EVERY.as_secs_f32() / 2.0;
    assert_eq!(waking.step(&north, &going, at(soon)), None);
    let later = settled + WAKE_EVERY.as_secs_f32();
    assert_eq!(waking.step(&north, &going, at(later)), Some(2.0));
}

/// The car standing at `x`.
fn stands_at(x: f32) -> Body {
    Body::at([x, 0.0, 0.0], 0.0)
}

#[test]
fn a_copy_asleep_where_its_car_no_longer_stands_is_put_there() {
    let start = Instant::now();
    let at = |share: f32| start + ASLEEP_BESIDE.mul_f32(share);
    let mut waking = Waking::default();
    assert!(!waking.beside(&asleep(0.0), &stands_at(5.0), start));
    assert!(!waking.beside(&asleep(0.0), &stands_at(5.0), at(0.5)));
    assert!(waking.beside(&asleep(0.0), &stands_at(5.0), at(1.0)));
    assert!(
        !waking.beside(&asleep(0.0), &stands_at(5.0), at(1.1)),
        "once"
    );
}

/// `asleep`, at `x`.
fn copy_at(x: f32) -> Seen {
    Seen {
        position: [x, 0.0, 0.0],
        ..asleep(0.0)
    }
}

#[test]
fn one_that_is_pushed_there_or_near_enough_or_driven_is_not() {
    let start = Instant::now();
    let mut going = stands_at(5.0);
    going.velocity = [3.0, 0.0, 0.0];
    for wanted in [stands_at(0.2), going] {
        let mut waking = Waking::default();
        assert!(!waking.beside(&asleep(0.0), &wanted, start));
        assert!(!waking.beside(&asleep(0.0), &wanted, start + ASLEEP_BESIDE * 2));
    }
    // The push closes half the gap each half second, looked at ten times a second.
    let mut waking = Waking::default();
    for tenth in 0..60u32 {
        let x = 5.0 - 5.0 * 0.5f32.powf(tenth as f32 / 5.0);
        let now = start + Duration::from_millis(u64::from(tenth) * 100);
        assert!(!waking.beside(&copy_at(x), &stands_at(5.0), now), "{x}");
    }
}

#[test]
fn one_that_moves_a_little_and_is_caught_is_put_there() {
    let start = Instant::now();
    let mut waking = Waking::default();
    let puts: Vec<u32> = (0..40)
        .filter(|tenth| {
            // A metre in the first second, then no further, though its speed reads as pushed.
            let mut copy = copy_at((*tenth as f32 / 10.0).min(1.0));
            copy.velocity = [2.0, 0.0, 0.0];
            let now = start + Duration::from_millis(u64::from(*tenth) * 100);
            waking.beside(&copy, &stands_at(5.0), now)
        })
        .collect();
    assert!(puts.first().is_some_and(|first| *first <= 21), "{puts:?}");
}

#[test]
fn a_copy_that_something_pushes_out_again_does_not_hop() {
    let start = Instant::now();
    let mut waking = Waking::default();
    // Pushed out each time, it sleeps beside the place again: looked at ten times a second for a minute.
    let mut puts = |place: f32, from: u32| -> Vec<u32> {
        (from..from + 600)
            .filter(|tenth| {
                let now = start + Duration::from_millis(u64::from(*tenth) * 100);
                waking.beside(&asleep(0.0), &stands_at(place), now)
            })
            .collect()
    };
    let first = puts(5.0, 0);
    assert_eq!(first.len(), MOST_TRIES as usize, "{first:?}");
    assert!(first[2] - first[1] > first[1] - first[0], "{first:?}");
    // Its car stands somewhere else: tried anew.
    assert_eq!(puts(9.0, 600).len(), MOST_TRIES as usize);
}

/// How fast the driver goes north in the stall tests, in metres a second.
const DRIVING: f32 = 5.0;

/// The driver `seconds` after setting off north at [`DRIVING`].
fn driving_at(seconds: f32) -> Body {
    Body {
        velocity: [0.0, DRIVING, 0.0],
        ..Body::at([0.0, DRIVING * seconds, 0.0], 0.0)
    }
}

/// A copy facing north that reads the speed it was given and has gone `share` of its driver's way
/// after `seconds`.
fn trailing(seconds: f32, share: f32) -> Seen {
    Seen {
        position: [0.0, DRIVING * seconds * share, 0.0],
        rotation: [0.0; 3],
        velocity: [0.0, DRIVING, 0.0],
    }
}

/// When, in tenths of a second from the start, a copy that goes `share` of its driver's way is
/// woken, looked at ten times a second for `tenths`.
fn wakes(share: f32, tenths: u32) -> Vec<u32> {
    let start = Instant::now();
    let mut waking = Waking::default();
    (0..tenths)
        .filter(|tenth| {
            let seconds = *tenth as f32 / 10.0;
            let now = start + Duration::from_secs_f32(seconds);
            let woken = waking.step(&trailing(seconds, share), &driving_at(seconds), now);
            woken.inspect(|along| assert_eq!(*along, DRIVING)).is_some()
        })
        .collect()
}

#[test]
fn a_copy_that_reads_the_speed_it_was_given_but_stays_is_woken() {
    let first = wakes(0.0, 30);
    let settled = (SETTLING.as_secs_f32() * 10.0) as u32;
    let window = (STALL_WINDOW.as_secs_f32() * 10.0).ceil() as u32;
    assert!(
        first
            .first()
            .is_some_and(|tenth| *tenth <= settled + window),
        "{first:?}"
    );
}

#[test]
fn one_that_goes_most_of_its_drivers_way_is_left() {
    assert_eq!(wakes(0.9, 600), Vec::<u32>::new());
}

#[test]
fn a_blocked_copy_is_woken_less_and_less_often() {
    let woken = wakes(0.0, 600);
    assert_eq!(woken.len(), MOST_TRIES as usize, "{woken:?}");
    assert!(
        woken
            .windows(3)
            .all(|three| three[2] - three[1] > three[1] - three[0]),
        "{woken:?}"
    );
}

#[test]
fn a_copy_put_in_place_while_its_driver_drives_is_woken() {
    let start = Instant::now();
    let mut waking = Waking::default();
    assert_eq!(waking.after_snap(&driving_at(3.0), start), Some(DRIVING));
    let west = Body {
        velocity: [-DRIVING, 0.0, 0.0],
        ..Body::at([0.0; 3], 90.0)
    };
    let along = waking.after_snap(&west, start + WAKE_EVERY);
    assert!(
        along.is_some_and(|along| (along - DRIVING).abs() < 1e-3),
        "{along:?}"
    );
}

#[test]
fn a_standing_driver_wakes_nothing() {
    let start = Instant::now();
    let mut waking = Waking::default();
    assert_eq!(waking.after_snap(&stands_at(4.0), start), None);
    let woken = (0..600u32).find(|tenth| {
        let now = start + Duration::from_millis(u64::from(*tenth) * 100);
        let mut copy = copy_at(0.0);
        copy.velocity = [0.0, 0.2, 0.0];
        waking.step(&copy, &stands_at(0.0), now).is_some()
    });
    assert_eq!(woken, None);
}

#[test]
fn a_copy_put_back_on_the_road_is_not_woken() {
    let start = Instant::now();
    let (copy, going) = (trailing(3.0, 1.0), driving_at(3.0));
    let mut waking = Waking::default();
    assert_eq!(waking.frame(&copy, &going, Some(Snap::Under), start), None);
    assert_eq!(
        waking.frame(&copy, &going, Some(Snap::Far), start),
        Some(DRIVING)
    );
}
