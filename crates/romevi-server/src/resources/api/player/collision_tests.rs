// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who passes through whom as the server keeps it for the scripts: who is told, late joiners, a
//! stop, a leave.
use super::{Book, left, spawned};
use romevi_session::order::{Order, PassThrough};
use std::sync::{Arc, Mutex};

/// The pass-through orders queued, as `(game, everyone, players)`.
fn taken(book: &mut Book) -> Vec<(u64, bool, Vec<u64>)> {
    std::mem::take(&mut book.orders)
        .into_iter()
        .filter_map(|(game, order)| match order {
            Order::PassThrough(PassThrough { everyone, players }) => {
                Some((game, everyone, players))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_ghost_is_told_to_every_game_in_the_world_and_goes_when_its_resource_stops() {
    let players = Arc::new(Mutex::new(Book::default()));
    {
        let mut book = super::book(&players);
        book.spawned.extend([1, 2, 3]);
        book.collisions.set_everyone(2, "zone", true);
        book.tell_collisions();
        assert_eq!(
            taken(&mut book),
            [(1, false, vec![2]), (2, true, vec![]), (3, false, vec![2])]
        );
    }
    // A game entering the world later is told its answer.
    spawned(&players, 4);
    assert_eq!(taken(&mut super::book(&players)), [(4, false, vec![2])]);
    super::stopped(&players, "zone");
    let told = taken(&mut super::book(&players));
    assert_eq!(told.len(), 4);
    assert!(
        told.iter()
            .all(|(_, everyone, list)| !everyone && list.is_empty())
    );
}

#[test]
fn a_pair_goes_with_a_player_who_leaves() {
    let players = Arc::new(Mutex::new(Book::default()));
    {
        let mut book = super::book(&players);
        book.spawned.extend([1, 2]);
        book.collisions.set_pair(1, 2, "race", true).unwrap();
        book.tell_collisions();
        assert_eq!(taken(&mut book), [(1, false, vec![2]), (2, false, vec![1])]);
    }
    left(&players, 2, None);
    assert_eq!(taken(&mut super::book(&players)), [(1, false, vec![])]);
}
