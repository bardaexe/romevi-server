// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use super::waits::{WaitFlags, WaitKind, Waiting, decide, lie_limp};

const GET_UP_BOUND: Duration = Duration::from_secs(3);
const FALL_BOUND: Duration = Duration::from_secs(1);
const SETTLES: Duration = Duration::from_millis(500);
const MOMENT: Duration = Duration::from_millis(100);

const GETTING_UP: WaitFlags = WaitFlags {
    limp: false,
    getting_up: true,
    falling: false,
    player_airborne: false,
    far: false,
};
const FALLING: WaitFlags = WaitFlags {
    limp: false,
    getting_up: false,
    falling: true,
    player_airborne: false,
    far: false,
};
const CLEAR: WaitFlags = WaitFlags {
    limp: false,
    getting_up: false,
    falling: false,
    player_airborne: false,
    far: false,
};

#[test]
fn holds_while_getting_up() {
    let start = Instant::now();
    let mut waiting = Waiting::default();
    assert_eq!(
        decide(&mut waiting, GETTING_UP, start),
        Some(WaitKind::GetUp)
    );
    let later = start + GET_UP_BOUND - MOMENT;
    assert_eq!(
        decide(&mut waiting, GETTING_UP, later),
        Some(WaitKind::GetUp)
    );
}

#[test]
fn holds_a_fall_while_its_player_is_on_the_ground() {
    let start = Instant::now();
    let mut waiting = Waiting::default();
    assert_eq!(decide(&mut waiting, FALLING, start), Some(WaitKind::Fall));
    let later = start + FALL_BOUND - MOMENT;
    assert_eq!(decide(&mut waiting, FALLING, later), Some(WaitKind::Fall));
}

#[test]
fn no_fall_hold_while_its_player_is_airborne() {
    let start = Instant::now();
    let mut waiting = Waiting::default();
    let airborne = WaitFlags {
        player_airborne: true,
        ..FALLING
    };
    assert_eq!(decide(&mut waiting, airborne, start), None);
    assert_eq!(waiting, Waiting::Free);
}

#[test]
fn releases_at_each_bound_and_stays_released() {
    for (flags, bound, kind) in [
        (GETTING_UP, GET_UP_BOUND, WaitKind::GetUp),
        (FALLING, FALL_BOUND, WaitKind::Fall),
    ] {
        let start = Instant::now();
        let mut waiting = Waiting::default();
        assert!(decide(&mut waiting, flags, start).is_some());
        assert_eq!(decide(&mut waiting, flags, start + bound), None);
        assert_eq!(waiting, Waiting::Spent(kind));
        assert_eq!(decide(&mut waiting, flags, start + bound + bound), None);
    }
}

#[test]
fn a_fresh_get_up_after_the_flags_clear_waits_in_full() {
    let start = Instant::now();
    let mut waiting = Waiting::default();
    decide(&mut waiting, GETTING_UP, start);
    assert_eq!(decide(&mut waiting, GETTING_UP, start + GET_UP_BOUND), None);
    let cleared = start + GET_UP_BOUND + MOMENT;
    assert_eq!(decide(&mut waiting, CLEAR, cleared), None);
    assert_eq!(waiting, Waiting::Free);
    let again = cleared + MOMENT;
    assert_eq!(
        decide(&mut waiting, GETTING_UP, again),
        Some(WaitKind::GetUp)
    );
    let nearly = again + GET_UP_BOUND - MOMENT;
    assert_eq!(
        decide(&mut waiting, GETTING_UP, nearly),
        Some(WaitKind::GetUp)
    );
}

#[test]
fn lying_limp_resets_the_wait() {
    let start = Instant::now();
    let mut waiting = Waiting::default();
    decide(&mut waiting, GETTING_UP, start);
    assert_eq!(decide(&mut waiting, GETTING_UP, start + GET_UP_BOUND), None);
    let limp = start + GET_UP_BOUND;
    lie_limp(&mut waiting, limp);
    assert_eq!(waiting, Waiting::Risen { since: limp });
    let up = limp + MOMENT;
    assert_eq!(decide(&mut waiting, GETTING_UP, up), Some(WaitKind::GetUp));
}

#[test]
fn limp_flag_resets_the_wait() {
    let start = Instant::now();
    let mut waiting = Waiting::default();
    decide(&mut waiting, GETTING_UP, start);
    let limp = WaitFlags {
        limp: true,
        ..GETTING_UP
    };
    assert_eq!(decide(&mut waiting, limp, start + MOMENT), None);
    assert_eq!(
        waiting,
        Waiting::Risen {
            since: start + MOMENT
        }
    );
}

#[test]
fn far_releases_at_once() {
    let start = Instant::now();
    let mut waiting = Waiting::default();
    decide(&mut waiting, GETTING_UP, start);
    let far = WaitFlags {
        far: true,
        ..GETTING_UP
    };
    assert_eq!(decide(&mut waiting, far, start + MOMENT), None);
    assert_eq!(waiting, Waiting::Free);
}

#[test]
fn a_fall_turning_into_a_get_up_restarts_the_clock() {
    let start = Instant::now();
    let mut waiting = Waiting::default();
    decide(&mut waiting, FALLING, start);
    let landed = start + FALL_BOUND - MOMENT;
    assert_eq!(
        decide(&mut waiting, GETTING_UP, landed),
        Some(WaitKind::GetUp)
    );
    let nearly = landed + GET_UP_BOUND - MOMENT;
    assert_eq!(
        decide(&mut waiting, GETTING_UP, nearly),
        Some(WaitKind::GetUp)
    );
    assert_eq!(
        decide(&mut waiting, GETTING_UP, landed + GET_UP_BOUND),
        None
    );
}

#[test]
fn a_get_up_after_a_fall_that_ran_out_waits_in_full() {
    let start = Instant::now();
    let mut waiting = Waiting::default();
    decide(&mut waiting, FALLING, start);
    assert_eq!(decide(&mut waiting, FALLING, start + FALL_BOUND), None);
    let landed = start + FALL_BOUND + MOMENT;
    assert_eq!(
        decide(&mut waiting, GETTING_UP, landed),
        Some(WaitKind::GetUp)
    );
    let nearly = landed + GET_UP_BOUND - MOMENT;
    assert_eq!(
        decide(&mut waiting, GETTING_UP, nearly),
        Some(WaitKind::GetUp)
    );
}

#[test]
fn up_from_lying_limp_it_waits_before_the_game_says_it_gets_up() {
    let limp = Instant::now();
    let mut waiting = Waiting::default();
    lie_limp(&mut waiting, limp);
    assert_eq!(
        decide(&mut waiting, CLEAR, limp + MOMENT),
        Some(WaitKind::GetUp)
    );
    let said = limp + MOMENT + MOMENT;
    assert_eq!(
        decide(&mut waiting, GETTING_UP, said),
        Some(WaitKind::GetUp)
    );
    assert_eq!(
        waiting,
        Waiting::Since {
            began: said,
            kind: WaitKind::GetUp
        }
    );
    assert_eq!(
        decide(&mut waiting, GETTING_UP, said + GET_UP_BOUND - MOMENT),
        Some(WaitKind::GetUp)
    );
}

#[test]
fn up_from_lying_limp_it_follows_after_the_settle_when_the_game_never_says_so() {
    let limp = Instant::now();
    let mut waiting = Waiting::default();
    lie_limp(&mut waiting, limp);
    assert_eq!(
        decide(&mut waiting, CLEAR, limp + SETTLES - MOMENT),
        Some(WaitKind::GetUp)
    );
    assert_eq!(decide(&mut waiting, CLEAR, limp + SETTLES), None);
    assert_eq!(waiting, Waiting::Free);
}

#[test]
fn far_ends_the_wait_after_lying_limp() {
    let limp = Instant::now();
    let mut waiting = Waiting::default();
    lie_limp(&mut waiting, limp);
    let far = WaitFlags { far: true, ..CLEAR };
    assert_eq!(decide(&mut waiting, far, limp + MOMENT), None);
    assert_eq!(waiting, Waiting::Free);
}

#[test]
fn lying_limp_again_restarts_the_settle() {
    let first = Instant::now();
    let mut waiting = Waiting::default();
    lie_limp(&mut waiting, first);
    let again = first + SETTLES - MOMENT;
    assert_eq!(decide(&mut waiting, CLEAR, again), Some(WaitKind::GetUp));
    lie_limp(&mut waiting, again);
    assert_eq!(
        decide(&mut waiting, CLEAR, first + SETTLES + MOMENT),
        Some(WaitKind::GetUp)
    );
    assert_eq!(decide(&mut waiting, CLEAR, again + SETTLES), None);
}
