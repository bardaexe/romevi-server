// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which doors a copy has (`super::doors_there`) over a fake game: no game.

use super::doors_there::{DoorCheck, DoorsThere, SIX_DOORS, read};

/// A game whose cars have `doors` (door bits), or that says nothing when `silent`.
#[derive(Default)]
struct Fake {
    doors: u16,
    silent: bool,
    /// The doors asked about, in order.
    asked: Vec<u8>,
}

impl DoorCheck for Fake {
    fn has_door(&mut self, _car: u128, door: u8) -> Option<bool> {
        self.asked.push(door);
        (!self.silent).then_some(self.doors & 1 << door != 0)
    }
}

/// A truck with rear doors 6 and 7: the six and those two; only the further doors are asked
/// about.
#[test]
fn a_copy_has_the_six_doors_and_the_further_ones_the_game_names() {
    let mut truck = Fake {
        doors: SIX_DOORS | 1 << 6 | 1 << 7,
        ..Fake::default()
    };
    assert_eq!(read(&mut truck, 1), Some(SIX_DOORS | 1 << 6 | 1 << 7));
    assert_eq!(truck.asked, (6..16).collect::<Vec<u8>>());
    // A model the game says has no further door, a motorbike among them: the six as before.
    let mut bike = Fake::default();
    assert_eq!(read(&mut bike, 1), Some(SIX_DOORS));
    // Door 15, the last a body carries.
    let mut last = Fake {
        doors: 1 << 15,
        ..Fake::default()
    };
    assert_eq!(read(&mut last, 1), Some(SIX_DOORS | 1 << 15));
}

/// The game not saying is no answer: the six doors, and it is asked again next time.
#[test]
fn a_game_that_does_not_say_leaves_the_six_doors_and_is_asked_again() {
    let mut game = Fake {
        silent: true,
        ..Fake::default()
    };
    assert_eq!(read(&mut game, 1), None);
    assert_eq!(game.asked, vec![6], "nothing more asked after no answer");
    let mut there = DoorsThere::default();
    assert_eq!(there.of(&mut game, 1, 0), SIX_DOORS);
    game.silent = false;
    game.doors = 1 << 7;
    assert_eq!(there.of(&mut game, 1, 0), SIX_DOORS | 1 << 7);
}

/// Read once per copy: again for another game entity or after a repair, never every frame.
#[test]
fn a_copy_s_doors_are_read_once_and_again_after_a_repair_or_a_new_body() {
    let mut game = Fake {
        doors: 1 << 6,
        ..Fake::default()
    };
    let mut there = DoorsThere::default();
    assert_eq!(there.known(1), SIX_DOORS, "not read yet");
    assert_eq!(there.of(&mut game, 1, 0), SIX_DOORS | 1 << 6);
    let asked = game.asked.len();
    assert_eq!(there.of(&mut game, 1, 0), SIX_DOORS | 1 << 6);
    assert_eq!(game.asked.len(), asked, "kept");
    assert_eq!(there.known(1), SIX_DOORS | 1 << 6);
    assert_eq!(there.known(2), SIX_DOORS, "another body is not known");
    game.doors = 1 << 6 | 1 << 8;
    assert_eq!(there.of(&mut game, 1, 1), SIX_DOORS | 1 << 6 | 1 << 8);
    assert_eq!(there.of(&mut game, 2, 1), SIX_DOORS | 1 << 6 | 1 << 8);
    assert_eq!(
        game.asked.len(),
        asked * 3,
        "read for the repair and the new body"
    );
}
