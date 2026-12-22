// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::entity::{ENTITY_BASE, EntityId};

use super::emergency::{REWRITE_EVERY, Write, Yielding};

fn vehicle(n: u64) -> EntityId {
    EntityId::new(u64::from(ENTITY_BASE) + n).unwrap()
}

#[test]
fn the_flag_is_written_on_each_new_copy_and_again_while_it_stands() {
    let start = Instant::now();
    let mut yielding = Yielding::default();
    let car = vehicle(1);
    let wanted = BTreeMap::from([(car, 0xA)]);
    assert_eq!(yielding.plan(&wanted, start), [Write::On(0xA)]);
    let soon = start + Duration::from_millis(100);
    assert!(yielding.plan(&wanted, soon).is_empty(), "nothing new");
    // Made again here: the new copy at once, the old one let go of.
    let remade = BTreeMap::from([(car, 0xB)]);
    assert_eq!(
        yielding.plan(&remade, soon),
        [Write::Off(0xA), Write::On(0xB)]
    );
    // Written again once it stood long enough.
    assert!(yielding.plan(&remade, soon + REWRITE_EVERY / 2).is_empty());
    assert_eq!(
        yielding.plan(&remade, soon + REWRITE_EVERY),
        [Write::On(0xB)]
    );
}

#[test]
fn the_flag_comes_off_only_the_copies_it_was_written_on() {
    let now = Instant::now();
    let mut yielding = Yielding::default();
    let (car, van) = (vehicle(1), vehicle(2));
    assert!(yielding.plan(&BTreeMap::new(), now).is_empty());
    let both = BTreeMap::from([(car, 0xA), (van, 0xB)]);
    assert_eq!(yielding.plan(&both, now), [Write::On(0xA), Write::On(0xB)]);
    // The car is no longer one (or left): its copy is let go of; the van's stays.
    let van_only = BTreeMap::from([(van, 0xB)]);
    assert_eq!(yielding.plan(&van_only, now), [Write::Off(0xA)]);
    assert!(yielding.plan(&van_only, now).is_empty());
    // The session ended: the van's copy, once, and nothing after.
    assert_eq!(yielding.let_go_all(), [Write::Off(0xB)]);
    assert!(yielding.let_go_all().is_empty());
    assert!(yielding.plan(&BTreeMap::new(), now).is_empty());
}

#[test]
fn a_handle_another_emergency_vehicle_now_has_keeps_its_flag() {
    let now = Instant::now();
    let mut yielding = Yielding::default();
    let (car, van) = (vehicle(1), vehicle(2));
    yielding.plan(&BTreeMap::from([(car, 0xA)]), now);
    // The game gave the car's old handle to the van's new copy.
    let swapped = BTreeMap::from([(car, 0xC), (van, 0xA)]);
    assert_eq!(
        yielding.plan(&swapped, now),
        [Write::On(0xC), Write::On(0xA)]
    );
}
