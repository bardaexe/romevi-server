// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's scenery objects resources hide, as the server keeps them.
use super::Book;
use super::scenery::MAX_SCENERY_HIDES;
use romevi_session::order::{Order, SceneryHide};

/// The scenery orders queued, as (game, model, place, hidden).
fn taken(book: &mut Book) -> Vec<(u64, u64, [f32; 3], bool)> {
    std::mem::take(&mut book.orders)
        .into_iter()
        .filter_map(|(game, order)| match order {
            Order::SceneryHide(SceneryHide { model, at, hidden }) => {
                Some((game, model, at, hidden))
            }
            _ => None,
        })
        .collect()
}

/// A bench's model key, past the signed 64-bit range.
const BENCH: u64 = 0xF696_E2E6_6386_F821;

#[test]
fn a_hidden_object_is_told_to_every_game_and_comes_back_when_its_hiders_stop() {
    let mut book = Book::default();
    book.spawned.extend([1, 2]);
    let at = [10.0, -20.5, 30.25];
    assert!(book.hide_scenery("park", BENCH, at));
    assert_eq!(
        taken(&mut book),
        [(1, BENCH, at, true), (2, BENCH, at, true)]
    );
    // The same place to the centimetre is the same object; another resource hides it too.
    assert!(book.scenery_hidden(BENCH, [10.001, -20.5, 30.25]));
    assert!(book.hide_scenery("event", BENCH, at));
    assert!(taken(&mut book).is_empty(), "hidden already");
    book.show_scenery_hides(3);
    assert_eq!(taken(&mut book), [(3, BENCH, at, true)]);
    book.stop_scenery_of("park");
    assert!(taken(&mut book).is_empty(), "the event still hides it");
    assert!(
        !book.show_scenery("park", BENCH, at),
        "the park hides it no more"
    );
    assert!(book.show_scenery("event", BENCH, at));
    assert_eq!(
        taken(&mut book),
        [(1, BENCH, at, false), (2, BENCH, at, false)]
    );
    assert!(!book.scenery_hidden(BENCH, at));
}

#[test]
fn the_server_keeps_a_bounded_number_of_hidden_objects() {
    let mut book = Book::default();
    for index in 0..MAX_SCENERY_HIDES {
        assert!(book.hide_scenery("many", BENCH, [index as f32, 0.0, 0.0]));
    }
    assert!(!book.hide_scenery("many", BENCH, [-1.0, 0.0, 0.0]));
    assert!(
        book.hide_scenery("other", BENCH, [0.0; 3]),
        "one kept already"
    );
}
