// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The room's planner on byte arrays: stock bytes are raised, anything else is left.

use super::*;

/// A made-up place of the size's form: `mov edx, 1000` (`BA` and the immediate). Not a place of
/// the game: the planner's tests only.
const MOVE: Site = Site {
    at: 0x10_0000,
    stock: &[0xBA, 0xE8, 0x03, 0x00, 0x00],
    immediate_at: 1,
};
/// A second made-up place of the same size: `mov r8d, 1000`.
const SECOND: Site = Site {
    at: 0x20_0000,
    stock: &[0x41, 0xB8, 0xE8, 0x03, 0x00, 0x00],
    immediate_at: 2,
};
/// The size both give.
const SIZE: u32 = 1_000;

fn stock(sites: &[Site]) -> Vec<Vec<u8>> {
    sites.iter().map(|site| site.stock.to_vec()).collect()
}

#[test]
fn no_known_place_changes_nothing() {
    assert_eq!(plan(SITES, &[], Some(0)), Plan::Leave(NOT_KNOWN));
}

#[test]
fn stock_places_of_one_size_are_raised_together_before_the_store_is_set_up() {
    let sites = [MOVE, SECOND];
    let to = SIZE + ARCHETYPE_FILE_ROOM;
    let Plan::Raise {
        writes,
        from,
        to: raised_to,
    } = plan(&sites, &stock(&sites), Some(0))
    else {
        panic!("raised");
    };
    assert_eq!((from, raised_to), (SIZE, to));
    assert_eq!(writes[0], (0x10_0000, raised(&MOVE, to)));
    assert_eq!(
        writes[1].1[..2],
        [0x41, 0xB8],
        "the instruction itself stays"
    );
    assert_eq!(immediate(&SECOND, &writes[1].1), Some(to));
    // Raised by an earlier load: said so, nothing written again, even once set up.
    let now: Vec<Vec<u8>> = writes.into_iter().map(|(_, bytes)| bytes).collect();
    assert_eq!(plan(&sites, &now, Some(to)), Plan::Already { to });
}

#[test]
fn a_store_set_up_or_unreadable_is_left_alone() {
    let sites = [MOVE];
    assert_eq!(
        plan(&sites, &stock(&sites), Some(SIZE)),
        Plan::Leave(TOO_LATE)
    );
    assert_eq!(plan(&sites, &stock(&sites), None), Plan::Leave(TOO_LATE));
}

#[test]
fn other_bytes_are_left_alone() {
    let sites = [MOVE, SECOND];
    let mut now = stock(&sites);
    now[1][0] ^= 1;
    assert_eq!(plan(&sites, &now, Some(0)), Plan::Leave(NOT_EXPECTED));
    assert_eq!(
        plan(&sites, &[Vec::new(), now[1].clone()], Some(0)),
        Plan::Leave(NOT_EXPECTED),
        "unreadable"
    );
    assert_eq!(
        plan(&sites, &stock(&sites)[..1], Some(0)),
        Plan::Leave(NOT_EXPECTED)
    );
}

#[test]
fn places_of_different_sizes_or_a_size_past_a_store_s_most_are_left_alone() {
    let other = Site {
        stock: &[0xBA, 0xE9, 0x03, 0x00, 0x00],
        ..MOVE
    };
    let sites = [other, SECOND];
    assert_eq!(
        plan(&sites, &stock(&sites), Some(0)),
        Plan::Leave(NOT_ONE_SIZE)
    );
    let huge = Site {
        stock: &[0xBA, 0x00, 0x00, 0x40, 0x00],
        ..MOVE
    };
    assert_eq!(
        plan(&[huge], &stock(&[huge]), Some(0)),
        Plan::Leave(NOT_ONE_SIZE)
    );
}
