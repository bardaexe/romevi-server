// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources hold of the game's world: the latest holder shows, the last one gives back.
use super::holds::{Full, Holds, Outcome};

#[test]
fn the_latest_holder_shows_and_the_last_to_let_go_gives_back() {
    let mut holds = Holds::<u64, bool>::default();
    assert_eq!(holds.hold("club", 1, true, 8), Ok(Outcome::Shows(true)));
    // The same wish from another resource changes nothing that shows.
    assert_eq!(holds.hold("bar", 1, true, 8), Ok(Outcome::Kept));
    assert_eq!(holds.hold("bar", 1, false, 8), Ok(Outcome::Shows(false)));
    assert_eq!(holds.get(&1), Some(&false));
    // The bar lets go: the club, holder before it, is in charge again.
    assert_eq!(holds.release("bar", &1), Some(Outcome::Shows(true)));
    assert_eq!(holds.release("bar", &1), None, "it holds it no more");
    assert_eq!(holds.release("club", &1), Some(Outcome::GivenBack));
    assert_eq!(holds.get(&1), None);
}

#[test]
fn a_stop_lets_go_of_everything_and_says_only_what_changed() {
    let mut holds = Holds::<u64, bool>::default();
    for (resource, key, value) in [
        ("a", 1, true),
        ("b", 1, true),
        ("a", 2, false),
        ("a", 3, true),
    ] {
        holds.hold(resource, key, value, 8).unwrap();
    }
    holds.hold("b", 3, false, 8).unwrap();
    holds.hold("a", 3, true, 8).unwrap();
    // 1: b still wants it shown, nothing changes; 2: a alone held it; 3: b's wish shows.
    assert_eq!(
        holds.stopped("a"),
        [(2, Outcome::GivenBack), (3, Outcome::Shows(false))]
    );
    assert_eq!(holds.shown(), [(1, true), (3, false)]);
    assert!(holds.stopped("a").is_empty());
}

#[test]
fn a_full_book_keeps_no_new_thing_but_changes_one_it_has() {
    let mut holds = Holds::<u64, ()>::default();
    assert_eq!(holds.hold("a", 1, (), 2), Ok(Outcome::Shows(())));
    assert_eq!(holds.hold("a", 2, (), 2), Ok(Outcome::Shows(())));
    assert_eq!(holds.hold("a", 3, (), 2), Err(Full));
    assert_eq!(holds.hold("b", 2, (), 2), Ok(Outcome::Kept));
    holds.release("a", &1);
    assert_eq!(holds.hold("a", 3, (), 2), Ok(Outcome::Shows(())));
}
