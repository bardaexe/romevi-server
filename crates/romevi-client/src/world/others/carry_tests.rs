// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a frame shows of the server's carries, and when the game is asked again.

use std::collections::BTreeMap;

use romevi_session::{Order, PlayerId};

use super::carry::{Shown, carried, clear, due, orders, steps};

fn shown(body: u128, carrier: u128) -> Shown {
    Shown {
        body,
        carrier,
        asks: 1,
        waited: 0,
        hung: false,
    }
}

#[test]
fn each_pair_with_both_bodies_is_shown_and_the_rest_let_go() {
    // Players 1 to 4; player 3 has no body here.
    let bodies = BTreeMap::from([(1, 0xA1), (2, 0xA2), (4, 0xA4)]);
    let told = [(1, 2), (3, 4)];
    let (let_go, wanted) = steps(&told, &BTreeMap::new(), &bodies);
    assert!(let_go.is_empty());
    assert_eq!(wanted, [(2, 0xA2, 0xA1)]);
    // Shown before: 2 on 1 stays; 4 on 3 goes (no carrier here); 5 is no longer told.
    let before = BTreeMap::from([
        (2, shown(0xA2, 0xA1)),
        (4, shown(0xA4, 0xA3)),
        (5, shown(0xA5, 0xA1)),
    ]);
    let (let_go, _) = steps(&told, &before, &bodies);
    assert_eq!(let_go, [4, 5]);
    // A stand-in made again: the old carry goes and the new body is carried.
    let remade = BTreeMap::from([(1, 0xA1), (2, 0xB2)]);
    let (let_go, wanted) = steps(&[(1, 2)], &before, &remade);
    assert_eq!(let_go, [2, 4, 5]);
    assert_eq!(wanted, [(2, 0xB2, 0xA1)]);
}

#[test]
fn an_unconfirmed_carry_is_asked_again_then_hung_by_hand() {
    let mut carry = shown(1, 2);
    assert_eq!(due(&carry), (false, false));
    carry.waited = 30;
    assert_eq!(due(&carry), (true, false));
    carry.asks = 4;
    assert_eq!(due(&carry), (false, true));
    carry.hung = true;
    assert_eq!(due(&carry), (false, false));
}

#[test]
fn the_last_order_of_a_turn_counts_and_a_new_session_forgets_it() {
    let pairs = |pairs: Vec<(u64, u64)>| Order::Carries(romevi_session::order::Carries { pairs });
    orders(&[pairs(vec![(1, 2)]), pairs(vec![(3, 4)])]);
    assert!(carried(PlayerId::new(4)));
    assert!(!carried(PlayerId::new(2)) && !carried(PlayerId::new(3)));
    clear();
    assert!(!carried(PlayerId::new(4)));
}

#[test]
fn both_of_a_carry_have_a_part_in_it() {
    let told = [(1, 2)];
    assert!(super::carry::part_in(&told, 1) && super::carry::part_in(&told, 2));
    assert!(!super::carry::part_in(&told, 3));
}
