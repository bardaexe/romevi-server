// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The map parts this game keeps, against a game whose parts are a set.

use std::cell::RefCell;
use std::collections::BTreeSet;

use super::{GIVE_BACK_ROUNDS, Kept, Parts};

/// A game whose shown parts are a set; its answer or its changes can be made to fail.
#[derive(Default)]
struct TestGame {
    shown: RefCell<BTreeSet<u64>>,
    cannot_say: bool,
    refuses: bool,
}

impl Parts for TestGame {
    fn shown(&self, part: u64) -> Option<bool> {
        (!self.cannot_say).then(|| self.shown.borrow().contains(&part))
    }

    fn set(&self, part: u64, shown: bool) {
        if self.refuses {
            return;
        }
        if shown {
            self.shown.borrow_mut().insert(part);
        } else {
            self.shown.borrow_mut().remove(&part);
        }
    }
}

impl TestGame {
    fn shows(&self, part: u64) -> bool {
        self.shown.borrow().contains(&part)
    }
}

#[test]
fn a_part_goes_back_to_what_the_game_had_before_the_server_changed_it() {
    let game = TestGame::default();
    game.shown.borrow_mut().insert(2);
    let mut kept = Kept::default();
    kept.order(1, Some(true));
    kept.order(2, Some(false));
    kept.step(&game);
    assert!(game.shows(1) && !game.shows(2));
    kept.order(1, None);
    kept.order(2, None);
    kept.step(&game);
    assert!(
        !game.shows(1) && game.shows(2),
        "1 was hidden before, 2 shown"
    );
    kept.step(&game);
    assert!(kept.parts.is_empty(), "forgotten once as they were");
}

#[test]
fn a_change_the_game_did_not_take_is_tried_again() {
    let mut game = TestGame {
        refuses: true,
        ..TestGame::default()
    };
    let mut kept = Kept::default();
    kept.order(5, Some(true));
    kept.step(&game);
    assert!(!game.shows(5));
    game.refuses = false;
    kept.step(&game);
    assert!(game.shows(5), "taken at the next round");
}

#[test]
fn a_part_the_game_could_not_say_of_is_left_as_it_is_when_given_back() {
    let mut game = TestGame {
        cannot_say: true,
        ..TestGame::default()
    };
    let mut kept = Kept::default();
    kept.order(9, Some(true));
    kept.step(&game);
    game.cannot_say = false;
    kept.order(9, None);
    kept.step(&game);
    assert!(game.shows(9), "perhaps the world's own: left shown");
    assert!(kept.parts.is_empty());
}

#[test]
fn a_give_back_the_game_never_takes_is_given_up() {
    let mut game = TestGame::default();
    let mut kept = Kept::default();
    kept.order(3, Some(true));
    kept.step(&game);
    game.refuses = true;
    kept.order(3, None);
    for _ in 0..GIVE_BACK_ROUNDS {
        kept.step(&game);
        assert_eq!(kept.parts.len(), 1);
    }
    kept.step(&game);
    assert!(kept.parts.is_empty());
}

#[test]
fn a_session_end_gives_every_part_back_and_an_unknown_give_back_is_ignored() {
    let game = TestGame::default();
    let mut kept = Kept::default();
    kept.order(4, None);
    assert!(kept.parts.is_empty());
    kept.order(4, Some(true));
    kept.order(6, Some(true));
    kept.step(&game);
    kept.give_back_all();
    kept.step(&game);
    assert!(game.shown.borrow().is_empty());
}
