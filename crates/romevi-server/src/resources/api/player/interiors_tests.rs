// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The interiors' entity sets as the server keeps them: who is told, late joiners, a stop.
use super::Book;
use super::interiors::{MAX_INTERIOR_SETS, MAX_INTERIOR_SETS_PER_RESOURCE};
use romevi_session::order::{InteriorSet, Order};

/// The entity set orders queued, as (game, set, on).
fn taken(book: &mut Book) -> Vec<(u64, u32, bool)> {
    std::mem::take(&mut book.orders)
        .into_iter()
        .filter_map(|(game, order)| match order {
            Order::InteriorSet(InteriorSet { set, on, .. }) => Some((game, set, on)),
            _ => None,
        })
        .collect()
}

#[test]
fn an_entity_set_is_told_to_every_game_and_goes_back_when_its_resource_stops() {
    let mut book = Book::default();
    book.spawned.extend([1, 2]);
    let at = [10.0, 20.0, 30.0];
    assert!(book.set_interior("club", at, 7, true));
    assert_eq!(taken(&mut book), [(1, 7, true), (2, 7, true)]);
    // The same place, a centimetre's rounding off, is the same interior.
    assert_eq!(book.interior_set([10.001, 20.0, 30.0], 7), Some(true));
    assert_eq!(book.interior_set(at, 8), None);
    assert!(book.set_interior("bar", at, 8, false));
    taken(&mut book);
    // A game entering later is told each set.
    book.show_interiors(3);
    assert_eq!(taken(&mut book), [(3, 7, true), (3, 8, false)]);
    // The club stops: its set goes back off; the bar's stays.
    book.stop_interiors_of("club");
    assert_eq!(taken(&mut book), [(1, 7, false), (2, 7, false)]);
    assert_eq!(book.interior_set(at, 7), None);
    assert_eq!(book.interior_set(at, 8), Some(false));
}

#[test]
fn the_server_keeps_a_bounded_number_of_entity_sets() {
    let mut book = Book::default();
    let half = MAX_INTERIOR_SETS_PER_RESOURCE as u32;
    for set in 0..MAX_INTERIOR_SETS as u32 {
        let resource = if set < half { "many" } else { "more" };
        assert!(book.set_interior(resource, [0.0; 3], set, true));
    }
    assert!(!book.set_interior("other", [0.0; 3], u32::MAX, true));
    // One it keeps already can still change.
    assert!(book.set_interior("many", [0.0; 3], 0, false));
}

#[test]
fn one_resource_keeps_at_most_its_share_of_entity_sets() {
    let mut book = Book::default();
    let share = MAX_INTERIOR_SETS_PER_RESOURCE as u32;
    for set in 0..share {
        assert!(book.set_interior("greedy", [0.0; 3], set, true));
    }
    assert!(!book.set_interior("greedy", [0.0; 3], share, true));
    // Neither may it take over another's: that would be one more of its own.
    assert!(book.set_interior("club", [5.0; 3], 1, true));
    assert!(!book.set_interior("greedy", [5.0; 3], 1, false));
    // One it keeps already still changes, and another resource still has room.
    assert!(book.set_interior("greedy", [0.0; 3], 0, false));
    assert!(book.set_interior("club", [5.0; 3], 2, true));
    // Once it stops, its places are free again.
    book.stop_interiors_of("greedy");
    assert!(book.set_interior("greedy", [0.0; 3], share, true));
}
