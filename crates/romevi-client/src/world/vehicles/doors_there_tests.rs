// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which doors a copy has (`super::doors_there`) over a fake game: no game.

use std::time::Instant;

use super::doors_there::{ASK_AGAIN, DoorCheck, DoorsThere, read};

/// A two-door car's doors, as read in the game: 1 and 3.
const TWO_DOORS: u32 = 1 << 1 | 1 << 3;

/// A game whose cars have `doors` (door bits), with no list of them while that is 0, or that says
/// nothing when `silent`.
#[derive(Default)]
struct Fake {
    doors: u32,
    silent: bool,
    /// How often anything was asked.
    asked: usize,
}

impl DoorCheck for Fake {
    fn count(&mut self, _car: u128) -> Option<i64> {
        self.asked += 1;
        (!self.silent).then_some(self.doors.count_ones().into())
    }

    fn has_door(&mut self, _car: u128, door: u8) -> Option<bool> {
        self.asked += 1;
        (!self.silent).then_some(self.doors & 1 << door != 0)
    }
}

fn game(doors: u32) -> Fake {
    Fake {
        doors,
        ..Fake::default()
    }
}

/// The doors the game names and no others, the last number there is among them.
#[test]
fn a_copy_has_the_doors_the_game_names() {
    for doors in [TWO_DOORS, 0b11_1111 | 1 << 17, 1 << 31] {
        assert_eq!(read(&mut game(doors), 1), Some(doors));
    }
}

/// A car whose list is not there yet, and a motorbike, are not cars without doors.
#[test]
fn no_list_is_no_answer_and_is_asked_again_now_and_then() {
    let start = Instant::now();
    let mut far = game(0);
    let mut there = DoorsThere::default();
    assert_eq!(there.of(&mut far, (1, 0), start), None);
    let asked = far.asked;
    far.doors = TWO_DOORS;
    assert_eq!(there.of(&mut far, (1, 0), start + ASK_AGAIN / 2), None);
    assert_eq!(far.asked, asked, "not every frame");
    assert!(!there.came_late());
    assert_eq!(
        there.of(&mut far, (1, 0), start + ASK_AGAIN),
        Some(TWO_DOORS)
    );
    assert!(there.came_late(), "the server's doors are put on it now");
    assert!(!there.came_late(), "once");
    // A game that does not say is the same.
    let mut silent = Fake {
        silent: true,
        ..game(TWO_DOORS)
    };
    assert_eq!(DoorsThere::default().of(&mut silent, (1, 0), start), None);
}

/// Read once per copy: again for another game entity or after a repair, never every frame.
#[test]
fn a_copy_s_doors_are_read_once_and_again_after_a_repair_or_a_new_body() {
    let now = Instant::now();
    let mut car = game(TWO_DOORS);
    let mut there = DoorsThere::default();
    assert_eq!(there.known(1), None, "not read yet");
    assert_eq!(there.of(&mut car, (1, 0), now), Some(TWO_DOORS));
    assert!(!there.came_late(), "it had them from the start");
    let asked = car.asked;
    assert_eq!(there.of(&mut car, (1, 0), now), Some(TWO_DOORS));
    assert_eq!(car.asked, asked, "kept");
    assert_eq!(there.known(1), Some(TWO_DOORS));
    assert_eq!(there.known(2), None, "another body is not known");
    car.doors |= 1 << 17;
    let more = TWO_DOORS | 1 << 17;
    assert_eq!(there.of(&mut car, (1, 1), now), Some(more));
    assert_eq!(there.of(&mut car, (2, 1), now), Some(more));
    assert_eq!(car.asked, asked * 3, "for the repair and the new body");
}

/// A copy that lost its list reads as shut and is not believed; its list back is late again.
#[test]
fn a_copy_that_lost_its_list_waits_for_it() {
    let start = Instant::now();
    let mut car = game(TWO_DOORS);
    let mut there = DoorsThere::default();
    there.of(&mut car, (1, 0), start);
    assert!(!there.lost_by(&mut car, 1, start), "its doors are shut");
    car.doors = 0;
    assert!(there.lost_by(&mut car, 1, start));
    assert_eq!(there.known(1), None);
    car.doors = TWO_DOORS;
    assert_eq!(
        there.of(&mut car, (1, 0), start + ASK_AGAIN),
        Some(TWO_DOORS)
    );
    assert!(there.came_late());
}
