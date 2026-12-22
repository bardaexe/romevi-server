// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The scenery hides this game keeps, against a game that records what is done to it.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use super::kept::{HIDE_RANGE, Kept, MAX_HIDES, REFRESH, Scenery};

/// A game that records the model hides made and taken back, and has one loose object.
#[derive(Default)]
struct TestGame {
    calls: RefCell<Vec<&'static str>>,
    /// Whether the loose object is there, and whether it is hidden.
    object: Option<RefCell<bool>>,
}

impl Scenery for TestGame {
    type Hidden = ();

    fn hide_model(&self, _: u64, _: [f32; 3]) {
        self.calls.borrow_mut().push("hide");
    }

    fn unhide_model(&self, _: u64, _: [f32; 3]) {
        self.calls.borrow_mut().push("unhide");
    }

    fn hide_object(&self, _: u64, _: [f32; 3]) -> Option<()> {
        let object = self.object.as_ref()?;
        *object.borrow_mut() = true;
        Some(())
    }

    fn still(&self, _: u64, _: [f32; 3], _: &()) -> bool {
        self.object.is_some()
    }

    fn restore(&self, _: &()) {
        if let Some(object) = &self.object {
            *object.borrow_mut() = false;
        }
    }
}

impl TestGame {
    fn calls(&self) -> Vec<&'static str> {
        std::mem::take(&mut self.calls.borrow_mut())
    }
}

const BENCH: u64 = 0xF696_E2E6_6386_F821;
const AT: [f32; 3] = [100.0, 200.0, 30.0];

#[test]
fn a_hide_is_made_near_the_player_made_again_and_taken_back_far_away() {
    let game = TestGame::default();
    let mut kept = Kept::new();
    let start = Instant::now();
    kept.order(BENCH, AT, true);
    kept.step(&game, None, start);
    assert!(game.calls().is_empty(), "no player, nothing made");
    kept.step(&game, Some(AT), start);
    assert_eq!(game.calls(), ["hide"]);
    kept.step(&game, Some(AT), start + Duration::from_millis(500));
    assert!(game.calls().is_empty(), "not due yet");
    kept.step(&game, Some(AT), start + REFRESH);
    assert_eq!(
        game.calls(),
        ["unhide", "hide"],
        "made again for what streamed in"
    );
    let far = [AT[0] + HIDE_RANGE + 1.0, AT[1], AT[2]];
    kept.step(&game, Some(far), start + REFRESH);
    assert_eq!(game.calls(), ["unhide"]);
    assert_eq!(
        kept.hides.len(),
        1,
        "still kept for when the player comes back"
    );
}

#[test]
fn a_hide_given_back_takes_its_model_hide_and_gives_the_loose_object_back() {
    let game = TestGame {
        object: Some(RefCell::new(false)),
        ..TestGame::default()
    };
    let mut kept = Kept::new();
    let now = Instant::now();
    kept.order(BENCH, AT, true);
    kept.step(&game, Some(AT), now);
    assert_eq!(game.object.as_ref().map(|o| *o.borrow()), Some(true));
    game.calls();
    // The same place to the centimetre is the same object.
    kept.order(BENCH, [100.001, 200.0, 30.0], false);
    kept.step(&game, Some(AT), now);
    assert_eq!(game.calls(), ["unhide"]);
    assert_eq!(game.object.as_ref().map(|o| *o.borrow()), Some(false));
    assert!(kept.hides.is_empty());
}

#[test]
fn a_session_end_gives_every_hide_back_and_the_book_is_bounded() {
    let game = TestGame::default();
    let mut kept = Kept::new();
    let now = Instant::now();
    kept.order(BENCH, AT, false);
    assert!(
        kept.hides.is_empty(),
        "a give-back of nothing kept is ignored"
    );
    kept.order(BENCH, [f32::NAN, 0.0, 0.0], true);
    assert!(kept.hides.is_empty(), "not a place");
    for index in 0..=MAX_HIDES {
        kept.order(BENCH, [index as f32, 0.0, 0.0], true);
    }
    assert_eq!(kept.hides.len(), MAX_HIDES);
    kept.give_back_all();
    for _ in 0..MAX_HIDES {
        kept.step(&game, None, now);
    }
    assert!(kept.hides.is_empty());
}
