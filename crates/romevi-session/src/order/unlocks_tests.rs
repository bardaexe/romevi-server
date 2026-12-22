// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The order `unlocks` (protocol 50): its sample for `tests`, and which lists a game takes.
use super::*;
use crate::resource::Event;
use serde_json::json;

/// New in protocol 50: no event carried it before; the sample's event is its fields.
pub(super) fn sample() -> (Order, Event) {
    let fields = json!({"on": [0xF238_661Cu32], "off": [0x35FB_EA7Bu32, 7]});
    (
        Order::Unlocks(Unlocks {
            on: vec![0xF238_661C],
            off: vec![0x35FB_EA7B, 7],
        }),
        Event::new(UNLOCKS, vec![fields]).unwrap(),
    )
}

#[test]
fn item_unlocks_are_sorted_and_an_item_in_both_lists_is_off() {
    let told = |on: Vec<u32>, off: Vec<u32>| Unlocks { on, off }.checked();
    assert_eq!(told(Vec::new(), Vec::new()), Some(Vec::new()));
    assert_eq!(
        told(vec![9, 3, 3], vec![5, 9]),
        Some(vec![(3, true), (5, false), (9, false)])
    );
    let most = MAX_ITEM_UNLOCKS as u32;
    assert!(told((0..most).collect(), Vec::new()).is_some());
    assert!(told((0..most).collect(), vec![most]).is_none());
}
