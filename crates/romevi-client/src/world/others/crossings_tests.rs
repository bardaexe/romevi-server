// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Tests of [`super::crossings`]: which remote cars and remote walkers are kept from touching.

use romevi_session::{Action, PlayerId, action};

use super::crossings::{
    CROSSING_CHECKS, CROSSING_FLAT, CROSSING_HEIGHT, CROSSING_PAIRS, Footing, Placed, close_pairs,
    pairs, walks,
};

fn player(id: u64) -> PlayerId {
    PlayerId::new(id)
}

fn body(id: u64, guid: u128, at: [f32; 3]) -> Placed {
    (player(id), guid, at)
}

#[test]
fn only_a_car_and_a_walker_near_each_other_are_a_pair() {
    let cars = [body(1, 0xC1, [0.0; 3])];
    let near = body(2, 0xA2, [CROSSING_FLAT - 1.0, 0.0, 0.0]);
    let far = body(3, 0xA3, [CROSSING_FLAT + 1.0, 0.0, 0.0]);
    assert_eq!(pairs(&cars, &[near, far], None), [(0xC1, 0xA2)]);
}

#[test]
fn a_walker_above_or_below_the_car_is_no_pair() {
    let cars = [body(1, 0xC1, [0.0; 3])];
    let above = body(2, 0xA2, [1.0, 0.0, CROSSING_HEIGHT + 1.0]);
    let below = body(3, 0xA3, [1.0, 0.0, -CROSSING_HEIGHT - 1.0]);
    assert!(pairs(&cars, &[above, below], None).is_empty());
}

#[test]
fn a_player_s_own_car_and_body_are_no_pair() {
    let cars = [body(1, 0xC1, [0.0; 3])];
    let same_player = body(1, 0xA1, [1.0, 0.0, 0.0]);
    assert!(pairs(&cars, &[same_player], None).is_empty());
}

#[test]
fn the_car_the_local_player_sits_in_is_no_pair() {
    let cars = [body(1, 0xC1, [0.0; 3]), body(4, 0xC4, [0.0, 3.0, 0.0])];
    let walker = body(2, 0xA2, [1.0, 0.0, 0.0]);
    assert_eq!(pairs(&cars, &[walker], Some(0xC1)), [(0xC4, 0xA2)]);
}

#[test]
fn the_nearest_pairs_come_first() {
    let cars = [body(1, 0xC1, [0.0; 3])];
    let walkers = [
        body(2, 0xA2, [4.0, 0.0, 0.0]),
        body(3, 0xA3, [1.0, 0.0, 0.0]),
        body(4, 0xA4, [2.0, 0.0, 0.0]),
    ];
    assert_eq!(
        pairs(&cars, &walkers, None),
        [(0xC1, 0xA3), (0xC1, 0xA4), (0xC1, 0xA2)]
    );
}

#[test]
fn a_crowd_at_one_spot_gives_the_most_pairs_from_a_bounded_list() {
    const CROWD: u64 = 500;
    let cars: Vec<Placed> = (0..CROWD)
        .map(|id| body(id, u128::from(id) + 1, [0.0; 3]))
        .collect();
    let walkers: Vec<Placed> = (CROWD..2 * CROWD)
        .map(|id| body(id, u128::from(id) + 1, [0.0; 3]))
        .collect();
    assert!(close_pairs(&cars, &walkers, None).len() <= CROSSING_CHECKS);
    assert_eq!(pairs(&cars, &walkers, None).len(), CROSSING_PAIRS);
}

#[test]
fn a_stand_in_walks_only_on_foot_placed_free_and_up() {
    let walking = Footing {
        on_foot: true,
        action: Action::default(),
        carried: false,
        fastened: false,
        placed: true,
    };
    assert!(walks(walking));
    let down = |flags| Footing {
        action: Action {
            flags,
            ..Action::default()
        },
        ..walking
    };
    assert!(!walks(down(action::RAGDOLL)));
    assert!(!walks(down(action::DEAD)));
    assert!(!walks(Footing {
        on_foot: false,
        ..walking
    }));
    assert!(!walks(Footing {
        carried: true,
        ..walking
    }));
    assert!(!walks(Footing {
        fastened: true,
        ..walking
    }));
    assert!(!walks(Footing {
        placed: false,
        ..walking
    }));
}
