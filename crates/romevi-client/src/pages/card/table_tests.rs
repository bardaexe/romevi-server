// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The card on its table: polls and frames at given moments.

use std::cell::Cell;

use super::*;

const ENTER: u32 = 0x0d;
const TAB: u32 = 0x09;

#[derive(Default)]
struct NoDesk(Cell<(i32, i32)>);

impl Desk for NoDesk {
    fn clipboard(&self) -> Option<String> {
        None
    }

    fn move_cursor(&self, right: i32, down: i32) {
        let (x, y) = self.0.get();
        self.0.set((x + right, y + down));
    }

    fn still(&self) -> bool {
        false
    }
}

fn card(answers: &[Answer], ready: bool) -> Card {
    Card {
        place: Place::Middle,
        heading: "Connection lost".to_owned(),
        note: String::new(),
        answers: answers.to_vec(),
        ready,
    }
}

fn keys(keys: &[u32]) -> Poll<'_> {
    Poll {
        keys,
        front: true,
        pointer: (5, 5),
        size: (1920, 1080),
        ..Poll::default()
    }
}

/// `table` with `poll` at `now`, for itself.
fn polled(table: &mut Table, poll: &Poll, now: Instant) -> Option<Cursor> {
    table.poll(poll, true, now, &NoDesk::default())
}

#[test]
fn a_key_that_was_meant_for_the_game_is_no_answer() {
    let start = Instant::now();
    let mut table = Table::new();
    table.show(card(&[Answer::Leave], true), false, start);
    assert_eq!(
        polled(&mut table, &keys(&[ENTER]), start),
        Some(Cursor::Arrow)
    );
    // Still held once it settled: nothing. Let go and pressed anew: the answer, once.
    let settled = start + SETTLES;
    polled(&mut table, &keys(&[ENTER]), settled);
    assert_eq!(table.take_answer(), None);
    polled(&mut table, &keys(&[]), settled);
    polled(&mut table, &keys(&[ENTER]), settled);
    assert_eq!(table.take_answer(), Some(Answer::Leave));
    assert_eq!(table.take_answer(), None);
}

#[test]
fn leaving_while_it_is_still_tried_needs_a_choice_first() {
    let start = Instant::now();
    let mut table = Table::new();
    table.show(card(&[Answer::Leave], false), false, start);
    polled(&mut table, &keys(&[]), start);
    let settled = start + SETTLES;
    for pressed in [&[ENTER][..], &[], &[TAB], &[]] {
        polled(&mut table, &keys(pressed), settled);
        assert_eq!(table.take_answer(), None);
    }
    // The seconds left change its words: what was chosen stays.
    let mut fewer = card(&[Answer::Leave], false);
    fewer.note = "41 seconds left".to_owned();
    table.show(fewer, false, settled);
    polled(&mut table, &keys(&[ENTER]), settled);
    assert_eq!(table.take_answer(), Some(Answer::Leave));
}

#[test]
fn a_strip_takes_no_input_and_neither_does_a_card_under_the_player_s_own_overlay() {
    let start = Instant::now();
    let mut table = Table::new();
    let strip = Card {
        place: Place::Strip,
        ..card(&[], false)
    };
    table.show(strip, false, start);
    assert_eq!(polled(&mut table, &keys(&[ENTER]), start), None);
    assert!(!table.has_the_middle());
    table.show(card(&[Answer::TryAgain, Answer::Leave], true), false, start);
    assert!(table.has_the_middle());
    let settled = start + SETTLES;
    let desk = NoDesk::default();
    assert_eq!(table.poll(&keys(&[ENTER]), false, settled, &desk), None);
    // The key that closed the overlay is not one for the card.
    polled(&mut table, &keys(&[ENTER]), settled);
    assert_eq!(table.take_answer(), None);
}

#[test]
fn a_click_answers_where_the_buttons_were_drawn() {
    let start = Instant::now();
    let mut table = Table::new();
    table.show(card(&[Answer::TryAgain, Answer::Leave], true), false, start);
    let button = |x| Panel {
        x,
        y: 0,
        width: 10,
        height: 10,
    };
    table.drawn(vec![button(100), button(0)], start);
    polled(&mut table, &keys(&[]), start);
    let settled = start + SETTLES;
    assert_eq!(
        polled(&mut table, &keys(&[LEFT_BUTTON]), settled),
        Some(Cursor::Hand)
    );
    assert_eq!(table.take_answer(), Some(Answer::Leave));
}

#[test]
fn it_works_only_while_it_is_drawn_and_asked() {
    let start = Instant::now();
    let mut table = Table::new();
    table.show(card(&[Answer::Leave], true), false, start);
    assert!(!table.works(start));
    table.drawn(Vec::new(), start);
    assert!(!table.works(start), "seen, but not to be answered");
    polled(&mut table, &keys(&[]), start);
    assert!(table.works(start));
    assert!(!table.works(start + LATELY));
}

#[test]
fn it_comes_and_goes_softly_and_does_not_move_for_who_wants_no_motion() {
    let start = Instant::now();
    let mut table = Table::new();
    table.show(card(&[], false), false, start);
    let first = table.view(start).unwrap();
    assert_eq!((first.there, first.away), (0.0, 1.0));
    let half = table.view(start + COMES / 2).unwrap();
    assert!(half.there > 0.8 && half.there < 1.0, "quick at first");
    let there = start + COMES;
    assert_eq!(table.view(there).unwrap().there, 1.0);
    // Another card in its place does not come anew.
    table.show(card(&[Answer::Leave], true), false, there);
    assert_eq!(table.view(there).unwrap().there, 1.0);
    table.hide(there);
    let going = table.view(there + GOES / 2).unwrap();
    assert!((going.there - 0.5).abs() < 0.01);
    assert_eq!(table.view(there + GOES), None);
    table.show(card(&[], false), true, start);
    assert_eq!(table.view(start).unwrap().away, 0.0);
}
