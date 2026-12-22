// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The table of fastenings alone: the cycle and depth checks, the orders, the carried grace.
use std::time::{Duration, Instant};

use romevi_session::Order;
use romevi_session::order::Fastened;

use super::{CARRIED_GRACE, Fastenings, How, MAX_DEPTH};

#[test]
fn a_cycle_and_a_chain_too_long_are_invalid() {
    let mut table = Fastenings::default();
    assert!(table.invalid(1, 1));
    table.fasten(2, 1, How::default());
    table.fasten(3, 2, How::default());
    // 1 fastened to 3 would close the ring 3 -> 2 -> 1 -> 3.
    assert!(table.invalid(1, 3));
    assert!(!table.invalid(4, 3));
    // A chain of MAX_DEPTH links is the longest.
    let mut chain = Fastenings::default();
    let top = 100;
    for link in 0..MAX_DEPTH as u64 - 1 {
        chain.fasten(top + link + 1, top + link, How::default());
    }
    let last = top + MAX_DEPTH as u64 - 1;
    assert!(!chain.invalid(last + 1, last));
    chain.fasten(last + 1, last, How::default());
    assert!(chain.invalid(last + 2, last + 1));
    // Hanging a chain under someone counts its links too.
    assert!(chain.invalid(top, 1));
}

#[test]
fn letting_go_tells_every_game_and_carries_the_motion_for_the_grace() {
    let now = Instant::now();
    let mut table = Fastenings::default();
    table.fasten(2, 1, How::default());
    assert!(table.carried(2, now));
    let (target, order) = table.unfasten(2, now).unwrap();
    assert_eq!(target, 1);
    assert_eq!(
        order,
        Order::Fastened(Fastened {
            set: Vec::new(),
            clear: vec![2],
        })
    );
    assert!(table.unfasten(2, now).is_none());
    assert!(table.carried(2, now + CARRIED_GRACE - Duration::from_millis(1)));
    assert!(!table.carried(2, now + CARRIED_GRACE));
    table.forget_released(now + CARRIED_GRACE);
    assert!(table.is_empty());
}

#[test]
fn a_subject_who_left_is_cleared_once_without_a_target() {
    let mut table = Fastenings::default();
    table.fasten(2, 1, How::default());
    table.fasten(3, 1, How::default());
    assert_eq!(table.attached_to(1), [2, 3]);
    table.left(2);
    table.left(9);
    assert_eq!(
        table.take_unsaid(),
        Some(Order::Fastened(Fastened {
            set: Vec::new(),
            clear: vec![2],
        }))
    );
    assert_eq!(table.take_unsaid(), None);
    assert_eq!(table.pairs(), [(3, 1)]);
    assert!(table.everyone().is_some());
}
