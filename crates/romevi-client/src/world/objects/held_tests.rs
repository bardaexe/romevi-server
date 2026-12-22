// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A shared door moved, held, locked and given back, on a game that is told and says what it was told.

use std::time::{Duration, Instant};

use romevi_session::entity::{ObjectDetail, Role, object_flag};
use romevi_session::held_door::{Held, Pace};

use super::held::{Door, Doors, LOOK_EVERY};

/// A game with one door.
#[derive(Default)]
struct Fake {
    away: bool,
    open: f32,
    story: bool,
    calls: Vec<String>,
}

impl Doors for Fake {
    fn find(&mut self) -> Option<i64> {
        (!self.away).then_some(5)
    }

    fn open(&mut self, _: i64) -> Option<f32> {
        Some(self.open)
    }

    fn goal(&mut self, _: i64) -> Option<f32> {
        Some(self.open)
    }

    fn put(&mut self, _: i64, open: f32, at_once: bool) {
        self.open = open;
        let how = if at_once { "at once" } else { "its own way" };
        self.calls.push(format!("{open:.2} {how}"));
    }

    fn lock(&mut self, _: i64, locked: bool) {
        self.calls.push(format!("lock {locked}"));
    }

    fn story_locked(&mut self, _: i64) -> bool {
        self.story
    }

    fn story_lock(&mut self, _: i64, locked: bool) {
        self.story = locked;
        self.calls.push(format!("story {locked}"));
    }
}

fn said(locked: bool, held: Option<Held>) -> ObjectDetail {
    let flags = object_flag::LOCKED * u8::from(locked);
    ObjectDetail {
        held,
        ..ObjectDetail::new(Role::Door, flags)
    }
}

fn held(open: i8, pace: Pace) -> Option<Held> {
    Some(Held { open, pace })
}

fn taken(game: &mut Fake) -> Vec<String> {
    std::mem::take(&mut game.calls)
}

#[test]
fn a_door_with_a_time_goes_evenly_and_its_lock_waits_until_it_is_shut_again() {
    let start = Instant::now();
    let after = |ms: u64| start + Duration::from_millis(ms);
    let (mut door, mut game) = (Door::default(), Fake::default());
    assert_eq!(door.step(&mut game, &said(true, None), start), Some(true));
    assert_eq!(door.locked_door(), Some(5));
    assert_eq!(taken(&mut game), ["lock true"]);
    let opening = held(
        100,
        Pace::Timed {
            from: 0,
            left: 2000,
        },
    );
    door.step(&mut game, &said(true, opening), after(10));
    assert_eq!(taken(&mut game), ["lock false", "0.00 at once"]);
    door.step(&mut game, &said(true, opening), after(1010));
    assert_eq!(taken(&mut game), ["0.50 at once"]);
    // Said again a little behind: on from where this game's own door is.
    let again = held(
        100,
        Pace::Timed {
            from: 45,
            left: 1000,
        },
    );
    door.step(&mut game, &said(true, again), after(1010));
    door.step(&mut game, &said(true, again), after(1510));
    // There by the server's clock: this game's own door still arrives by itself.
    let there = held(100, Pace::Rest);
    door.step(&mut game, &said(true, there), after(1600));
    door.step(&mut game, &said(true, there), after(2010));
    let moved = [
        "0.50 at once",
        "0.75 at once",
        "0.79 at once",
        "1.00 at once",
    ];
    assert_eq!(taken(&mut game), moved);
    assert_eq!(door.locked_door(), None);
    door.step(&mut game, &said(true, held(0, Pace::Rest)), after(3000));
    assert_eq!(taken(&mut game), ["lock true", "0.00 at once"]);
}

#[test]
fn a_held_door_is_put_back_and_found_open_by_who_comes_later() {
    let start = Instant::now();
    let (mut door, mut game) = (Door::default(), Fake::default());
    let open = said(false, held(-60, Pace::Rest));
    game.away = true;
    door.step(&mut game, &open, start);
    assert!(taken(&mut game).is_empty());
    game.away = false;
    door.step(&mut game, &open, start + LOOK_EVERY);
    assert_eq!(taken(&mut game), ["lock false", "-0.60 at once"]);
    // The game shut it behind someone.
    game.open = 0.0;
    door.step(&mut game, &open, start + LOOK_EVERY * 3 / 2);
    assert!(taken(&mut game).is_empty());
    door.step(&mut game, &open, start + LOOK_EVERY * 2);
    assert_eq!(taken(&mut game), ["-0.60 its own way"]);
    // It was away and is made anew.
    game.away = true;
    door.step(&mut game, &open, start + LOOK_EVERY * 3);
    (game.away, game.open) = (false, 0.0);
    door.step(&mut game, &open, start + LOOK_EVERY * 4);
    assert_eq!(taken(&mut game), ["-0.60 at once"]);
}

#[test]
fn the_story_s_lock_is_off_while_a_door_is_held_and_back_after() {
    let start = Instant::now();
    let (mut door, mut game) = (Door::default(), Fake::default());
    game.story = true;
    door.step(&mut game, &said(false, None), start);
    assert_eq!(taken(&mut game), ["lock false"]);
    let opening = said(false, held(100, Pace::Own));
    door.step(&mut game, &opening, start + LOOK_EVERY);
    assert_eq!(taken(&mut game), ["story false", "1.00 its own way"]);
    door.step(&mut game, &said(false, None), start + LOOK_EVERY * 2);
    assert_eq!(taken(&mut game), ["0.00 its own way", "story true"]);
    // A held door that leaves the view goes back the same way.
    door.step(&mut game, &opening, start + LOOK_EVERY * 3);
    taken(&mut game);
    door.give_back(&mut game);
    assert_eq!(taken(&mut game), ["0.00 its own way", "story true"]);
}
