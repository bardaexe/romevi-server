// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::Instant;

use romevi_session::order::Sits as SitsOrder;
use romevi_session::sit::{HELD_WITHIN, Sit, SitProblem};
use romevi_session::{Action, Order, PlayerId, Transform, action};

use super::{Refusal, SITS_PER_ORDER, STARTS_MAX, STARTS_WINDOW, Sits};

const BENCH: [f32; 3] = [100.0, 200.0, 30.0];

fn id(number: u64) -> PlayerId {
    PlayerId::new(number)
}

fn seat(scenario: u32) -> Sit {
    Sit {
        scenario,
        at: BENCH,
        heading: 180.0,
    }
}

/// A player standing `off` metres east of the bench, with `flags`.
fn pose(off: f32, flags: u16) -> Transform {
    Transform::new([BENCH[0] + off, BENCH[1], BENCH[2]], 0.0)
        .unwrap()
        .with_action(Action {
            flags,
            ..Action::default()
        })
        .unwrap()
}

fn told(order: Option<Order>) -> Vec<(u64, Option<Sit>)> {
    match order {
        Some(Order::Sits(SitsOrder { players })) => players,
        other => panic!("no sits order: {other:?}"),
    }
}

#[test]
fn a_sit_near_its_player_is_taken_and_told_once() {
    let (mut sits, now) = (Sits::default(), Instant::now());
    let first = sits.report(id(1), Some(seat(7)), Some(pose(0.5, 0)), now);
    assert_eq!(told(first.unwrap()), vec![(1, Some(seat(7)))]);
    assert_eq!(sits.get(id(1)), Some(seat(7)));
    // The same seat again: nothing to tell.
    let again = sits.report(id(1), Some(seat(7)), Some(pose(0.5, 0)), now);
    assert_eq!(again, Ok(None));
    // Standing up is told; standing again is nothing.
    assert_eq!(
        told(sits.report(id(1), None, None, now).unwrap()),
        vec![(1, None)]
    );
    assert_eq!(sits.report(id(1), None, None, now), Ok(None));
}

#[test]
fn a_sit_far_from_its_player_or_not_on_foot_is_refused() {
    let (mut sits, now) = (Sits::default(), Instant::now());
    let far = sits.report(id(1), Some(seat(7)), Some(pose(HELD_WITHIN + 0.1, 0)), now);
    assert_eq!(far, Err(Refusal::Far));
    for flags in [action::DEAD, action::IN_VEHICLE] {
        let out = sits.report(id(1), Some(seat(7)), Some(pose(0.0, flags)), now);
        assert_eq!(out, Err(Refusal::NotOnFoot));
    }
    assert_eq!(
        sits.report(id(1), Some(seat(7)), None, now),
        Err(Refusal::NotOnFoot)
    );
    let turned = Sit {
        heading: 400.0,
        ..seat(7)
    };
    assert_eq!(
        sits.report(id(1), Some(turned), Some(pose(0.0, 0)), now),
        Err(Refusal::Shape(SitProblem::Heading))
    );
    assert_eq!(sits.get(id(1)), None);
}

#[test]
fn new_seats_are_taken_only_so_often() {
    let (mut sits, now) = (Sits::default(), Instant::now());
    for scenario in 1..=u32::from(STARTS_MAX) {
        assert!(
            sits.report(id(1), Some(seat(scenario)), Some(pose(0.0, 0)), now)
                .is_ok()
        );
    }
    let over = sits.report(id(1), Some(seat(99)), Some(pose(0.0, 0)), now);
    assert_eq!(over, Err(Refusal::TooOften));
    assert_eq!(sits.get(id(1)), Some(seat(u32::from(STARTS_MAX))));
    // Standing up is never refused, and the window opens again later.
    assert!(sits.report(id(1), None, None, now).unwrap().is_some());
    let later = now + STARTS_WINDOW;
    assert!(
        sits.report(id(1), Some(seat(99)), Some(pose(0.0, 0)), later)
            .is_ok()
    );
    // Another player has a window of their own.
    assert!(
        sits.report(id(2), Some(seat(5)), Some(pose(0.0, 0)), now)
            .is_ok()
    );
}

#[test]
fn a_sit_ends_when_its_player_leaves_the_seat_dies_or_rides() {
    let now = Instant::now();
    let ends = |pose: Option<Transform>| {
        let mut sits = Sits::default();
        sits.report(id(1), Some(seat(7)), Some(pose_at_bench()), now)
            .unwrap();
        sits.follow(id(1), pose)
    };
    assert_eq!(ends(Some(pose(1.0, 0))), None, "still on the seat");
    assert_eq!(
        told(ends(Some(pose(HELD_WITHIN + 1.0, 0)))),
        vec![(1, None)]
    );
    assert_eq!(told(ends(Some(pose(0.0, action::DEAD)))), vec![(1, None)]);
    assert_eq!(
        told(ends(Some(pose(0.0, action::IN_VEHICLE)))),
        vec![(1, None)]
    );
    assert_eq!(told(ends(None)), vec![(1, None)], "out of the world");
    // Nobody seated: nothing to follow.
    assert_eq!(Sits::default().follow(id(1), None), None);
}

fn pose_at_bench() -> Transform {
    pose(0.0, 0)
}

#[test]
fn players_who_are_gone_are_forgotten_and_a_new_game_hears_everyone() {
    let (mut sits, now) = (Sits::default(), Instant::now());
    let seated = SITS_PER_ORDER as u64 + 3;
    for number in 1..=seated {
        sits.report(id(number), Some(seat(7)), Some(pose_at_bench()), now)
            .unwrap();
    }
    let all = sits.everyone();
    assert_eq!(all.len(), 2);
    let heard: usize = all.into_iter().map(|order| told(Some(order)).len()).sum();
    assert_eq!(heard as u64, seated);
    let gone = sits.forget_gone(|player| player.get() != 2);
    assert_eq!(told(gone), vec![(2, None)]);
    assert_eq!(sits.forget_gone(|player| player.get() != 2), None);
    assert_eq!(sits.get(id(2)), None);
}
