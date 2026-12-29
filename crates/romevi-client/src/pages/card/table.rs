// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The card that is up: how far it has come, which button is chosen, and what the player answered. The
//! clock and the player's desktop are passed in.

use std::time::{Duration, Instant};

use romevi_nui::social::ipc::Cursor;

use super::rule::{Hand, pressed};
use super::{Answer, Card, Place};
use crate::pages::host::LEFT_BUTTON;
use crate::pages::notice::Panel;
use crate::pages::social::{Desk, Hands, Poll, over};

/// How long it takes to come and to go.
const COMES: Duration = Duration::from_millis(200);
const GOES: Duration = Duration::from_millis(120);
/// How long a new one takes no key: one pressed for the game a moment ago is no answer.
const SETTLES: Duration = Duration::from_millis(500);
/// Drawn and asked for input this lately, the player can see it and answer.
const LATELY: Duration = Duration::from_secs(1);

/// What a frame shows of it.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::pages) struct View {
    pub(in crate::pages) card: Card,
    pub(in crate::pages) chosen: Option<usize>,
    /// How much of it is there, from 0 to 1.
    pub(in crate::pages) there: f32,
    /// How far it still has to move to its place, from 0 to 1: never when the player wants no motion.
    pub(in crate::pages) away: f32,
}

pub(super) struct Table {
    card: Option<Card>,
    /// Since when it is up, and since when its buttons are these.
    since: Option<Instant>,
    asked: Option<Instant>,
    /// The one that goes, and since when.
    going: Option<(View, Instant)>,
    chosen: Option<usize>,
    answer: Option<Answer>,
    still: bool,
    hands: Hands,
    /// Its buttons on the frame, as last drawn.
    places: Vec<Panel>,
    drawn: Option<Instant>,
    polled: Option<Instant>,
    /// The part of a pixel the stick has moved the cursor, for the next poll.
    moved: (f32, f32),
}

/// Quick at first, then slower and slower.
fn eased(share: f32) -> f32 {
    1.0 - (1.0 - share.clamp(0.0, 1.0)).powi(3)
}

fn lately(at: Option<Instant>, now: Instant) -> bool {
    at.is_some_and(|at| now.saturating_duration_since(at) < LATELY)
}

impl Table {
    pub(super) const fn new() -> Self {
        Self {
            card: None,
            since: None,
            asked: None,
            going: None,
            chosen: None,
            answer: None,
            still: false,
            hands: Hands::new(),
            places: Vec::new(),
            drawn: None,
            polled: None,
            moved: (0.0, 0.0),
        }
    }

    pub(super) fn says(&self, card: &Card) -> bool {
        self.card.as_ref() == Some(card)
    }

    /// `card` from `now` on; `still`: the player wants no motion. In the place of the one before it does
    /// not come anew, and with the same buttons the chosen one stays.
    pub(super) fn show(&mut self, card: Card, still: bool, now: Instant) {
        let before = self.card.as_ref();
        if before.is_none_or(|before| before.place != card.place) {
            self.since = Some(now);
        }
        if before.is_none_or(|before| before.answers != card.answers) {
            self.asked = Some(now);
            self.chosen = (card.ready && !card.answers.is_empty()).then_some(0);
            self.answer = None;
            self.places.clear();
        }
        self.still = still;
        self.going = None;
        self.card = Some(card);
    }

    pub(super) fn hide(&mut self, now: Instant) {
        self.going = self
            .view(now)
            .map(|view| (view, now))
            .filter(|_| self.card.is_some());
        self.card = None;
        self.answer = None;
        self.places.clear();
    }

    pub(super) fn take_answer(&mut self) -> Option<Answer> {
        self.answer.take()
    }

    pub(super) fn has_the_middle(&self) -> bool {
        self.card
            .as_ref()
            .is_some_and(|card| card.place == Place::Middle)
    }

    pub(super) fn works(&self, now: Instant) -> bool {
        self.card.is_some() && lately(self.drawn, now) && lately(self.polled, now)
    }

    pub(super) fn drawn(&mut self, places: Vec<Panel>, now: Instant) {
        self.drawn = Some(now);
        if self.card.is_some() {
            self.places = places;
        }
    }

    pub(super) fn view(&mut self, now: Instant) -> Option<View> {
        let share = |from: Instant, over: Duration| {
            now.saturating_duration_since(from).as_secs_f32() / over.as_secs_f32()
        };
        if let (Some(card), Some(since)) = (&self.card, self.since) {
            let there = eased(share(since, COMES));
            return Some(View {
                card: card.clone(),
                chosen: self.chosen,
                there,
                away: if self.still { 0.0 } else { 1.0 - there },
            });
        }
        let (view, since) = self.going.as_ref()?;
        let left = 1.0 - share(*since, GOES);
        if left <= 0.0 {
            self.going = None;
            return None;
        }
        Some(View {
            there: view.there * left,
            ..view.clone()
        })
    }

    /// One poll at `now`; `mine`: nothing else has the input. The cursor while the card has it.
    pub(super) fn poll(
        &mut self,
        poll: &Poll,
        mine: bool,
        now: Instant,
        desk: &dyn Desk,
    ) -> Option<Cursor> {
        let step = self.polled.replace(now).map_or(Duration::ZERO, |before| {
            now.saturating_duration_since(before)
        });
        let answers = self.card.as_ref().map(|card| card.answers.clone())?;
        if !mine || answers.is_empty() {
            self.hands.waits(poll);
            return None;
        }
        self.steer(poll, step, desk);
        if !self
            .asked
            .is_some_and(|asked| now.saturating_duration_since(asked) >= SETTLES)
        {
            self.hands.waits(poll);
            return Some(Cursor::Arrow);
        }
        let (keys, moved) = self.hands.pressed(poll);
        let hand = Hand {
            clicked: keys.contains(&LEFT_BUTTON),
            pressed: &keys,
            over: over(&self.places, poll.pointer),
            moved,
        };
        if let Some(button) = pressed(&hand, answers.len(), &mut self.chosen) {
            self.answer = answers.get(button).copied();
        }
        Some(if hand.over.is_some() {
            Cursor::Hand
        } else {
            Cursor::Arrow
        })
    }

    /// The controller's left stick moves the cursor, where the next poll finds it.
    fn steer(&mut self, poll: &Poll, step: Duration, desk: &dyn Desk) {
        if !poll.front {
            return;
        }
        let (x, y) = poll.pad.moves(step, poll.size.1);
        let (x, y) = (self.moved.0 + x, self.moved.1 + y);
        self.moved = (x.fract(), y.fract());
        let (right, down) = (x.trunc() as i32, y.trunc() as i32);
        if (right, down) != (0, 0) {
            desk.move_cursor(right, down);
        }
    }
}

#[cfg(test)]
#[path = "table_tests.rs"]
mod tests;
