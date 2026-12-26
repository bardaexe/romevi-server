// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The character step against a fake of the game: what is given back when leaving a server, and
//! what is tried again when the game refuses.

use serde_json::{Value, json};

use super::body::{self, ABILITY_SLOTS, Changed, Character, GIVE_BACK_TRIES, NO_DRAIN};

/// The game's character by hand, and every call made.
struct Fake {
    ped: Value,
    drain: f32,
    disabled: [bool; ABILITY_SLOTS.len()],
    /// The ped is still in the game.
    exists: bool,
    /// The game refuses every change.
    refuses: bool,
    calls: Vec<String>,
}

impl Fake {
    fn new() -> Self {
        Self {
            ped: json!("000000000000000000000000000000A1"),
            drain: 1.0,
            disabled: [false; ABILITY_SLOTS.len()],
            exists: true,
            refuses: false,
            calls: Vec::new(),
        }
    }

    fn calls(&mut self) -> Vec<String> {
        std::mem::take(&mut self.calls)
    }
}

impl Character for Fake {
    fn ped(&mut self) -> Option<Value> {
        Some(self.ped.clone())
    }

    fn drain(&mut self, _: &Value) -> Option<f32> {
        Some(self.drain)
    }

    fn set_drain(&mut self, _: &Value, drain: f32) -> bool {
        self.calls.push(format!("drain {drain}"));
        if !self.refuses {
            self.drain = drain;
        }
        !self.refuses
    }

    fn stamina(&mut self, _: &Value) -> (Option<f32>, Option<f32>) {
        (Some(100.0), Some(100.0))
    }

    fn restore_stamina(&mut self, _: &Value, amount: f32) {
        self.calls.push(format!("restore {amount}"));
    }

    fn ability_enabled(&mut self, _: &Value, slot: i64) -> bool {
        !self.disabled[slot as usize]
    }

    fn set_ability_disabled(&mut self, _: &Value, slot: i64, disabled: bool) -> bool {
        self.calls.push(format!("slot {slot} disabled {disabled}"));
        if !self.refuses {
            self.disabled[slot as usize] = disabled;
        }
        !self.refuses
    }

    fn exists(&mut self, _: &Value) -> bool {
        self.exists
    }
}

/// A character played on a server with stamina off: drain 0 and both slots disabled.
fn played(game: &mut Fake) -> Option<Changed> {
    let mut kept = None;
    body::step(game, &mut kept, false);
    assert_eq!(game.drain, NO_DRAIN);
    assert_eq!(game.disabled, [true; ABILITY_SLOTS.len()]);
    game.calls();
    kept
}

#[test]
fn leaving_gives_the_drain_and_the_slots_back_and_keeps_nothing() {
    let mut game = Fake::new();
    let mut kept = played(&mut game);
    body::left(&mut game, &mut kept);
    assert_eq!(game.drain, 1.0);
    assert_eq!(game.disabled, [false; ABILITY_SLOTS.len()]);
    assert_eq!(kept, None);
    // With nothing kept, a frame makes no game call.
    game.calls();
    body::retry(&mut game, &mut kept);
    assert!(game.calls().is_empty());
}

#[test]
fn a_give_back_the_game_refuses_is_kept_and_tried_on_the_next_frame() {
    let mut game = Fake::new();
    let mut kept = played(&mut game);
    game.refuses = true;
    body::left(&mut game, &mut kept);
    let changed = kept.as_ref().expect("kept while the game refuses");
    assert_eq!(changed.drain, Some(1.0));
    assert_eq!(changed.disabled, [true; ABILITY_SLOTS.len()]);
    game.calls();
    body::retry(&mut game, &mut kept);
    assert_eq!(
        game.calls(),
        ["drain 1", "slot 0 disabled false", "slot 1 disabled false"]
    );
    assert!(kept.is_some());
    // Once the game takes it, the record is gone.
    game.refuses = false;
    body::retry(&mut game, &mut kept);
    assert_eq!(game.drain, 1.0);
    assert_eq!(game.disabled, [false; ABILITY_SLOTS.len()]);
    assert_eq!(kept, None);
}

#[test]
fn a_slot_given_back_is_not_asked_again() {
    let mut game = Fake::new();
    let mut kept = played(&mut game);
    game.refuses = true;
    body::left(&mut game, &mut kept);
    // The game takes the slots back but the drain stays refused: only the drain is asked again.
    kept.as_mut().expect("kept").disabled = [false; ABILITY_SLOTS.len()];
    game.calls();
    body::retry(&mut game, &mut kept);
    assert_eq!(game.calls(), ["drain 1"]);
}

#[test]
fn a_ped_that_is_gone_drops_the_record_without_a_call() {
    let mut game = Fake::new();
    let mut kept = played(&mut game);
    game.refuses = true;
    body::left(&mut game, &mut kept);
    game.exists = false;
    game.calls();
    body::retry(&mut game, &mut kept);
    assert!(game.calls().is_empty());
    assert_eq!(kept, None);
}

#[test]
fn a_give_back_still_refused_after_its_tries_is_let_go() {
    let mut game = Fake::new();
    let mut kept = played(&mut game);
    game.refuses = true;
    body::left(&mut game, &mut kept);
    for _ in 1..GIVE_BACK_TRIES - 1 {
        body::retry(&mut game, &mut kept);
    }
    assert!(kept.is_some());
    body::retry(&mut game, &mut kept);
    assert_eq!(kept, None);
    game.calls();
    body::retry(&mut game, &mut kept);
    assert!(game.calls().is_empty());
}

#[test]
fn a_drain_the_game_refuses_when_stamina_is_on_again_is_kept_for_the_next_frame() {
    let mut game = Fake::new();
    let mut kept = played(&mut game);
    game.refuses = true;
    body::step(&mut game, &mut kept, true);
    assert_eq!(kept.as_ref().and_then(|changed| changed.drain), Some(1.0));
    game.refuses = false;
    body::step(&mut game, &mut kept, true);
    assert_eq!(game.drain, 1.0);
    assert_eq!(kept.as_ref().and_then(|changed| changed.drain), None);
}
