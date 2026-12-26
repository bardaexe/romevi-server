// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The ways into and out of a copy's seat, decided without the game.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use romevi_session::{PlayerId, action};

use super::ways::{ENTER_FOR, FINISH_FOR, LEAVE_FOR, Look, SETTLE, Step, UNREAD_FOR, Ways};

/// What the stand-in's game says, and how often it was asked.
struct Seen {
    stands: bool,
    near: bool,
    seat_free: bool,
    able: bool,
    getting_in: Option<bool>,
    sits: bool,
    asked: usize,
}

impl Default for Seen {
    fn default() -> Self {
        Self {
            stands: true,
            near: true,
            seat_free: true,
            able: true,
            getting_in: Some(true),
            sits: false,
            asked: 0,
        }
    }
}

impl Look for Seen {
    fn stands(&mut self) -> bool {
        self.asked += 1;
        self.stands
    }
    fn near(&mut self) -> bool {
        self.asked += 1;
        self.near
    }
    fn seat_free(&mut self) -> bool {
        self.asked += 1;
        self.seat_free
    }
    fn able(&mut self) -> bool {
        self.asked += 1;
        self.able
    }
    fn getting_in(&mut self) -> Option<bool> {
        self.asked += 1;
        self.getting_in
    }
    fn sits(&mut self) -> bool {
        self.asked += 1;
        self.sits
    }
}

const PLAYER: PlayerId = PlayerId::new(4);
const SEAT: (u128, i8) = (0xCA, 0);
const WAY_IN: u16 = action::BOARDING;
const SEATED: u16 = action::IN_VEHICLE;
const WAY_OUT: u16 = action::IN_VEHICLE | action::BOARDING;

fn after(start: Instant, millis: u64) -> Instant {
    start + Duration::from_millis(millis)
}

#[test]
fn without_the_flag_nothing_changes_and_the_game_is_not_asked() {
    let (mut ways, mut seen, now) = (Ways::default(), Seen::default(), Instant::now());
    for flags in [0, SEATED, action::DEAD | action::BOARDING] {
        assert_eq!(ways.step(PLAYER, SEAT, flags, &mut seen, now), Step::Plain);
    }
    assert_eq!(seen.asked, 0);
    assert!(ways.players().is_empty());
}

#[test]
fn a_way_in_starts_once_and_is_waited_for_while_the_stand_in_gets_in() {
    let (mut ways, mut seen, start) = (Ways::default(), Seen::default(), Instant::now());
    assert_eq!(
        ways.step(PLAYER, SEAT, WAY_IN, &mut seen, start),
        Step::Enter
    );
    assert_eq!(ways.players(), [PLAYER]);
    // Not read back while the task settles, and not given again.
    seen.getting_in = Some(false);
    assert_eq!(
        ways.step(PLAYER, SEAT, WAY_IN, &mut seen, after(start, 100)),
        Step::Wait
    );
    seen.getting_in = Some(true);
    let settled = SETTLE.as_millis() as u64;
    assert_eq!(
        ways.step(PLAYER, SEAT, WAY_IN, &mut seen, after(start, settled + 100)),
        Step::Wait
    );
    // Its player sits; the stand-in still gets in for a while, then sits: nothing more to do.
    let sat = settled + 500;
    assert_eq!(
        ways.step(PLAYER, SEAT, SEATED, &mut seen, after(start, sat)),
        Step::Wait
    );
    (seen.getting_in, seen.sits) = (Some(false), true);
    assert_eq!(
        ways.step(PLAYER, SEAT, SEATED, &mut seen, after(start, sat + 200)),
        Step::Plain
    );
    assert!(ways.players().is_empty());
    // Over: the seated flags never start it again.
    assert_eq!(
        ways.step(PLAYER, SEAT, SEATED, &mut seen, after(start, sat + 300)),
        Step::Plain
    );
}

#[test]
fn a_way_in_is_not_started_for_a_moving_copy_a_taken_seat_or_a_far_stand_in() {
    let now = Instant::now();
    let refused: [fn(&mut Seen); 4] = [
        |seen| seen.stands = false,
        |seen| seen.seat_free = false,
        |seen| seen.near = false,
        |seen| seen.able = false,
    ];
    for refuse in refused {
        let (mut ways, mut seen) = (Ways::default(), Seen::default());
        refuse(&mut seen);
        assert_eq!(ways.step(PLAYER, SEAT, WAY_IN, &mut seen, now), Step::Plain);
        // Not asked again while the flag stays.
        let asked = seen.asked;
        assert_eq!(
            ways.step(PLAYER, SEAT, WAY_IN, &mut seen, after(now, 50)),
            Step::Plain
        );
        assert_eq!(seen.asked, asked);
    }
}

#[test]
fn a_way_in_ends_within_its_bounds_with_the_stand_in_seated() {
    let start = Instant::now();
    // The longest way in.
    let (mut ways, mut seen) = (Ways::default(), Seen::default());
    ways.step(PLAYER, SEAT, WAY_IN, &mut seen, start);
    let longest = ENTER_FOR.as_millis() as u64;
    assert_eq!(
        ways.step(PLAYER, SEAT, WAY_IN, &mut seen, after(start, longest - 1)),
        Step::Wait
    );
    assert_eq!(
        ways.step(PLAYER, SEAT, WAY_IN, &mut seen, after(start, longest)),
        Step::Seat
    );
    // Its player sat and the stand-in is still not in after `FINISH_FOR`.
    let (mut ways, mut seen) = (Ways::default(), Seen::default());
    ways.step(PLAYER, SEAT, WAY_IN, &mut seen, start);
    ways.step(PLAYER, SEAT, SEATED, &mut seen, after(start, 1000));
    let finish = 1000 + FINISH_FOR.as_millis() as u64;
    assert_eq!(
        ways.step(PLAYER, SEAT, SEATED, &mut seen, after(start, finish)),
        Step::Seat
    );
    // The stand-in cannot be read for `UNREAD_FOR`.
    let (mut ways, mut seen) = (Ways::default(), Seen::default());
    ways.step(PLAYER, SEAT, WAY_IN, &mut seen, start);
    seen.getting_in = None;
    let settled = SETTLE.as_millis() as u64;
    let unread = settled + UNREAD_FOR.as_millis() as u64;
    assert_eq!(
        ways.step(PLAYER, SEAT, WAY_IN, &mut seen, after(start, settled)),
        Step::Wait
    );
    assert_eq!(
        ways.step(PLAYER, SEAT, WAY_IN, &mut seen, after(start, unread)),
        Step::Seat
    );
    // The stand-in stopped getting in without sitting, or the copy drove off.
    let (mut ways, mut seen) = (Ways::default(), Seen::default());
    ways.step(PLAYER, SEAT, WAY_IN, &mut seen, start);
    seen.getting_in = Some(false);
    assert_eq!(
        ways.step(PLAYER, SEAT, WAY_IN, &mut seen, after(start, settled)),
        Step::Seat
    );
    let (mut ways, mut seen) = (Ways::default(), Seen::default());
    ways.step(PLAYER, SEAT, WAY_IN, &mut seen, start);
    seen.stands = false;
    assert_eq!(
        ways.step(PLAYER, SEAT, WAY_IN, &mut seen, after(start, 100)),
        Step::Seat
    );
}

#[test]
fn a_way_out_starts_once_and_the_stand_in_is_not_seated_again_meanwhile() {
    let (mut ways, mut seen, start) = (Ways::default(), Seen::default(), Instant::now());
    seen.sits = true;
    assert_eq!(
        ways.step(PLAYER, SEAT, WAY_OUT, &mut seen, start),
        Step::Leave
    );
    seen.sits = false;
    let leave = LEAVE_FOR.as_millis() as u64;
    assert_eq!(
        ways.step(PLAYER, SEAT, WAY_OUT, &mut seen, after(start, 100)),
        Step::Wait
    );
    // The bit went and the server still seats its player: waited for all the same.
    assert_eq!(
        ways.step(PLAYER, SEAT, SEATED, &mut seen, after(start, leave - 1)),
        Step::Wait
    );
    // After it the server still seats the player: back in the seat.
    assert_eq!(
        ways.step(PLAYER, SEAT, SEATED, &mut seen, after(start, leave)),
        Step::Seat
    );
    // A stand-in that does not sit in the copy, or a moving one, has no way out.
    let (mut ways, mut seen) = (Ways::default(), Seen::default());
    assert_eq!(
        ways.step(PLAYER, SEAT, WAY_OUT, &mut seen, start),
        Step::Plain
    );
    let (mut ways, mut seen) = (Ways::default(), Seen::default());
    (seen.sits, seen.stands) = (true, false);
    assert_eq!(
        ways.step(PLAYER, SEAT, WAY_OUT, &mut seen, start),
        Step::Plain
    );
}

#[test]
fn a_way_goes_with_its_seat_and_with_its_player() {
    let (mut ways, mut seen, start) = (Ways::default(), Seen::default(), Instant::now());
    ways.step(PLAYER, SEAT, WAY_IN, &mut seen, start);
    // Another seat: a new way.
    let other = (SEAT.0, 1);
    assert_eq!(
        ways.step(PLAYER, other, WAY_IN, &mut seen, after(start, 50)),
        Step::Enter
    );
    // No longer seated anywhere: forgotten.
    ways.keep_only(&BTreeSet::new());
    assert!(ways.players().is_empty());
    assert_eq!(
        ways.step(PLAYER, other, WAY_IN, &mut seen, after(start, 100)),
        Step::Enter
    );
    ways.clear();
    assert!(ways.players().is_empty());
}
