// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A ped's fall, step by step, with a stand-in body that records what it was asked.

use std::time::{Duration, Instant};

use super::falls::{Able, Body, Fall, RISE_LIMIT, STEADY, Step, step};

/// How long the tests' falls last, in milliseconds.
const FALL_MS: u16 = 2000;

/// A body that records the calls, limp and getting up as the test says.
#[derive(Default)]
struct Stand {
    calls: Vec<&'static str>,
    /// The game has a way to make it go limp.
    able: bool,
    limp: bool,
    getting_up: bool,
    /// The times it was asked to go limp for, in milliseconds.
    asked_ms: Vec<u16>,
}

impl Body for Stand {
    fn release(&mut self) {
        self.calls.push("release");
    }
    fn go_limp(&mut self, ms: u16) -> bool {
        self.calls.push("limp");
        self.asked_ms.push(ms);
        if self.able {
            self.limp = true;
        }
        self.able
    }
    fn limp(&self) -> bool {
        self.limp
    }
    fn getting_up(&self) -> bool {
        self.getting_up
    }
    fn hold(&mut self) {
        self.calls.push("hold");
    }
}

fn able_body() -> Stand {
    Stand {
        able: true,
        ..Stand::default()
    }
}

fn after(start: Instant, ms: u64) -> Instant {
    start + Duration::from_millis(ms)
}

/// A copy that saw fall 0 and is asked fall 1: down from `start`.
fn fallen(body: &mut Stand, start: Instant) -> Fall {
    let mut fall = Fall::Up { seen: 0 };
    let asked = (1, FALL_MS);
    assert_eq!(
        step(&mut fall, asked, Able::default(), body, start),
        Step::Falling
    );
    fall
}

/// `fall` stepped once at `now` with fall 1.
fn at(fall: &mut Fall, body: &mut Stand, now: Instant) -> Step {
    step(fall, (1, FALL_MS), Able::default(), body, now)
}

#[test]
fn a_copy_new_to_this_game_does_not_replay_a_fall() {
    let now = Instant::now();
    let (mut fall, mut body) = (Fall::default(), able_body());
    assert_eq!(
        step(&mut fall, (7, FALL_MS), Able::default(), &mut body, now),
        Step::Nothing
    );
    assert_eq!(fall, Fall::Up { seen: 7 });
    assert_eq!(
        step(&mut fall, (7, FALL_MS), Able::default(), &mut body, now),
        Step::Nothing
    );
    assert!(body.calls.is_empty());
}

#[test]
fn a_new_number_lets_go_then_goes_limp() {
    let start = Instant::now();
    let mut body = able_body();
    let fall = fallen(&mut body, start);
    assert_eq!(body.calls, ["release", "limp"]);
    assert!(fall.active());
}

/// A body that can go limp is asked once, for the fall's own time, and through the whole fall
/// nothing but letting go, going limp and holding again is done to it (its invincibility stays
/// as the server has it).
#[test]
fn a_fall_asks_for_its_time_once_and_holds_after_a_steady_second() {
    let start = Instant::now();
    let mut body = able_body();
    let mut fall = fallen(&mut body, start);
    let over = after(start, FALL_MS.into());
    at(&mut fall, &mut body, over);
    body.limp = false;
    at(&mut fall, &mut body, over);
    assert_eq!(at(&mut fall, &mut body, over + STEADY), Step::Rose);
    assert_eq!(body.asked_ms, [FALL_MS]);
    assert_eq!(body.calls, ["release", "limp", "hold"]);
}

#[test]
fn a_game_with_no_way_stays_up_and_holds_again() {
    let start = Instant::now();
    let mut body = Stand::default();
    let mut fall = Fall::Up { seen: 0 };
    assert_eq!(at(&mut fall, &mut body, start), Step::Nothing);
    assert_eq!(body.calls, ["release", "limp", "hold"]);
    assert_eq!(fall, Fall::Up { seen: 1 });
    assert_eq!(at(&mut fall, &mut body, start), Step::Nothing);
    assert_eq!(body.calls.len(), 3, "a number is taken once");
}

#[test]
fn nothing_is_held_while_it_lies() {
    let start = Instant::now();
    let mut body = able_body();
    let mut fall = fallen(&mut body, start);
    for ms in [0, 500, 1999] {
        assert_eq!(at(&mut fall, &mut body, after(start, ms)), Step::Falling);
    }
    assert!(!body.calls.contains(&"hold"));
}

#[test]
fn it_is_not_held_in_the_frame_the_ragdoll_ends() {
    let start = Instant::now();
    let mut body = able_body();
    let mut fall = fallen(&mut body, start);
    let over = after(start, FALL_MS.into());
    assert_eq!(at(&mut fall, &mut body, over), Step::Falling);
    body.limp = false;
    assert_eq!(at(&mut fall, &mut body, over), Step::Falling);
    assert!(!body.calls.contains(&"hold"));
}

#[test]
fn standing_must_last_a_steady_second() {
    let start = Instant::now();
    let mut body = able_body();
    let mut fall = fallen(&mut body, start);
    let over = after(start, FALL_MS.into());
    at(&mut fall, &mut body, over);
    body.limp = false;
    at(&mut fall, &mut body, over);
    // A flicker of limp starts the second again.
    body.limp = true;
    at(&mut fall, &mut body, over + STEADY / 2);
    body.limp = false;
    let stood = over + STEADY / 2 + Duration::from_millis(1);
    assert_eq!(at(&mut fall, &mut body, stood), Step::Falling);
    assert_eq!(at(&mut fall, &mut body, over + STEADY), Step::Falling);
    assert_eq!(at(&mut fall, &mut body, stood + STEADY), Step::Rose);
    assert_eq!(body.calls.last(), Some(&"hold"));
    assert_eq!(fall, Fall::Up { seen: 1 });
}

#[test]
fn getting_up_is_not_standing() {
    let start = Instant::now();
    let mut body = able_body();
    let mut fall = fallen(&mut body, start);
    let over = after(start, FALL_MS.into());
    at(&mut fall, &mut body, over);
    (body.limp, body.getting_up) = (false, true);
    at(&mut fall, &mut body, over);
    assert_eq!(at(&mut fall, &mut body, over + STEADY * 2), Step::Falling);
    assert!(!body.calls.contains(&"hold"));
}

#[test]
fn a_fall_asked_meanwhile_is_not_started_later() {
    let start = Instant::now();
    let mut body = able_body();
    let mut fall = fallen(&mut body, start);
    let asked_again = (2, FALL_MS);
    let meanwhile = after(start, 500);
    step(
        &mut fall,
        asked_again,
        Able::default(),
        &mut body,
        meanwhile,
    );
    let over = after(start, FALL_MS.into());
    step(&mut fall, asked_again, Able::default(), &mut body, over);
    body.limp = false;
    step(&mut fall, asked_again, Able::default(), &mut body, over);
    let up = step(
        &mut fall,
        asked_again,
        Able::default(),
        &mut body,
        over + STEADY,
    );
    assert_eq!(up, Step::Rose);
    assert_eq!(fall, Fall::Up { seen: 2 });
    let later = over + STEADY * 2;
    step(&mut fall, asked_again, Able::default(), &mut body, later);
    assert_eq!(body.calls.iter().filter(|call| **call == "limp").count(), 1);
}

#[test]
fn a_dead_ped_is_left_alone() {
    let start = Instant::now();
    let dead = Able {
        dead: true,
        seated: false,
    };
    let (mut fall, mut body) = (Fall::Up { seen: 0 }, able_body());
    assert_eq!(
        step(&mut fall, (1, FALL_MS), dead, &mut body, start),
        Step::Nothing
    );
    assert!(body.calls.is_empty());
    // One that dies while it lies or gets up is never held again.
    let mut body = able_body();
    let mut fall = fallen(&mut body, start);
    assert_eq!(
        step(&mut fall, (1, FALL_MS), dead, &mut body, start),
        Step::Rose
    );
    let mut fall = fallen(&mut body, start);
    let over = after(start, FALL_MS.into());
    at(&mut fall, &mut body, over);
    assert_eq!(
        step(&mut fall, (1, FALL_MS), dead, &mut body, over),
        Step::Rose
    );
    assert!(!body.calls.contains(&"hold"));
}

#[test]
fn a_seated_ped_does_not_fall() {
    let now = Instant::now();
    let seated = Able {
        dead: false,
        seated: true,
    };
    let (mut fall, mut body) = (Fall::Up { seen: 0 }, able_body());
    assert_eq!(
        step(&mut fall, (1, FALL_MS), seated, &mut body, now),
        Step::Nothing
    );
    assert_eq!(fall, Fall::Up { seen: 1 });
    assert!(body.calls.is_empty());
}

#[test]
fn the_limit_gives_up_and_never_holds_a_limp_ped() {
    let start = Instant::now();
    let mut body = able_body();
    let mut fall = fallen(&mut body, start);
    let over = after(start, FALL_MS.into());
    at(&mut fall, &mut body, over);
    assert_eq!(at(&mut fall, &mut body, over + RISE_LIMIT), Step::Rose);
    assert!(!body.calls.contains(&"hold"), "still limp: not held");
    // One getting up at the limit is held.
    let mut body = able_body();
    let mut fall = fallen(&mut body, start);
    at(&mut fall, &mut body, over);
    (body.limp, body.getting_up) = (false, true);
    assert_eq!(at(&mut fall, &mut body, over + RISE_LIMIT), Step::Rose);
    assert_eq!(body.calls.last(), Some(&"hold"));
}
