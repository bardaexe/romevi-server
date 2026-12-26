// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The notices shown: posted at once, or in parts one after the other when the player's text size
//! leaves no room for the whole text (`romevi_game::ui::notice`).
//!
//! The parts wait here and not in the game: a feed of the game's shows several at once with the
//! newest on top, or drops what waits behind the first (both seen in the game, 2026-12-26).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use romevi_game::ui::notice::{self, Shown};
use serde_json::json;

use crate::game::{Game, native};

/// The most notices kept to take down; the game drops the old ones itself.
const MOST_KEPT: usize = 32;
/// The most parts that wait; past them a long text is not shown.
const MOST_WAITING: usize = 32;
/// Between two parts: the first fades out before the next comes.
const PAUSE: Duration = Duration::from_millis(500);

/// The game's feeds; the tests give a fake.
pub(super) trait Feed {
    /// The words as the notices that hold them whole.
    fn parts(&mut self, kind: &str, title: &str, text: &str) -> Vec<Shown>;
    /// Post one: the game's type and id, none when it refused.
    fn post(&mut self, shown: &Shown, seconds: f32) -> Option<(u32, u32)>;
    /// What shows the words of a refused one.
    fn instead(&mut self, refused: &Shown) -> Vec<Shown>;
    fn clear(&mut self, ty: u32, id: u32);
}

/// The game itself, on its thread in the features' tick.
pub(super) struct Live<'g, 'a>(pub(super) &'g Game<'a>);

impl Feed for Live<'_, '_> {
    fn parts(&mut self, kind: &str, title: &str, text: &str) -> Vec<Shown> {
        notice::kind(kind)
            // SAFETY: on the game's thread, in the features' tick.
            .map(|kind| unsafe { notice::parts(self.0.image(), kind, title, text) })
            .unwrap_or_default()
    }

    fn post(&mut self, shown: &Shown, seconds: f32) -> Option<(u32, u32)> {
        // SAFETY: as above.
        unsafe { notice::post(self.0.image(), shown, seconds) }
    }

    fn instead(&mut self, refused: &Shown) -> Vec<Shown> {
        // SAFETY: as above.
        unsafe { notice::instead(self.0.image(), refused) }
    }

    fn clear(&mut self, ty: u32, id: u32) {
        self.0
            .run(native!("_CLEAR_MESSAGE_REQUEST"), &[json!(ty), json!(id)]);
    }
}

/// One part of a long text: the kind that was asked for, and how long it was asked to stay.
struct Part {
    asked: String,
    shown: Shown,
    seconds: Option<f32>,
}

#[derive(Default)]
pub(super) struct Notices {
    /// Posted: the kind asked for, and the game's type and id.
    posted: VecDeque<(String, u32, u32)>,
    waiting: VecDeque<Part>,
    /// When the next part may come: the one before is gone then.
    next: Option<Instant>,
}

impl Notices {
    /// Show `words` (a title and a text) as `kind`: at once, or its parts from the next
    /// [`Self::step`] on, after those that wait already.
    pub(super) fn show(
        &mut self,
        feed: &mut impl Feed,
        kind: &str,
        (title, text): (&str, &str),
        seconds: Option<f32>,
    ) {
        let mut parts = feed.parts(kind, title, text);
        if let [whole] = parts.as_slice() {
            if self.post(feed, kind, whole, seconds) {
                return;
            }
            parts = feed.instead(whole);
            if let [whole] = parts.as_slice() {
                self.post(feed, kind, whole, seconds);
                return;
            }
        }
        if self.waiting.len() + parts.len() <= MOST_WAITING {
            self.waiting.extend(parts.into_iter().map(|shown| Part {
                asked: kind.to_owned(),
                shown,
                seconds,
            }));
        }
    }

    /// Once a frame: the next part, once the one before it is gone.
    pub(super) fn step(&mut self, feed: &mut impl Feed, now: Instant) {
        if self.next.is_some_and(|next| now < next) {
            return;
        }
        self.next = None;
        while let Some(part) = self.waiting.pop_front() {
            if self.post(feed, &part.asked, &part.shown, part.seconds) {
                let stays = notice::stays(&part.shown, part.seconds);
                self.next = Some(now + Duration::from_secs_f32(stays) + PAUSE);
                return;
            }
            for shown in feed.instead(&part.shown).into_iter().rev() {
                self.waiting.push_front(Part {
                    asked: part.asked.clone(),
                    shown,
                    seconds: part.seconds,
                });
            }
        }
    }

    /// Take down what was asked for as `kind`, or everything, with the parts still to come.
    pub(super) fn clear(&mut self, feed: &mut impl Feed, kind: Option<&str>) {
        let goes = |asked: &str| kind.is_none_or(|kind| kind == asked);
        let waited = self.waiting.len();
        self.waiting.retain(|part| !goes(&part.asked));
        if self.waiting.len() != waited {
            // The part shown now goes too: what is left need not wait for it.
            self.next = None;
        }
        self.posted.retain(|(asked, ty, id)| {
            if goes(asked) {
                feed.clear(*ty, *id);
            }
            !goes(asked)
        });
    }

    fn post(
        &mut self,
        feed: &mut impl Feed,
        asked: &str,
        shown: &Shown,
        seconds: Option<f32>,
    ) -> bool {
        let Some((ty, id)) = feed.post(shown, notice::stays(shown, seconds)) else {
            return false;
        };
        self.posted.retain(|(_, _, old)| *old != id);
        self.posted.push_back((asked.to_owned(), ty, id));
        if self.posted.len() > MOST_KEPT {
            self.posted.pop_front();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game with room for one word in a notice, whose help may be off.
    #[derive(Default)]
    struct Fake {
        help_off: bool,
        shown: Vec<(&'static str, String)>,
        cleared: Vec<u32>,
    }

    fn one(kind: &str, line: &str) -> Shown {
        let kind = notice::kind(kind).unwrap();
        Shown {
            kind,
            category: kind.category,
            title: String::new(),
            line: line.to_owned(),
        }
    }

    impl Feed for Fake {
        fn parts(&mut self, kind: &str, _: &str, text: &str) -> Vec<Shown> {
            text.split(' ').map(|word| one(kind, word)).collect()
        }
        fn post(&mut self, shown: &Shown, _: f32) -> Option<(u32, u32)> {
            if self.help_off && shown.kind.name == "tip" {
                return None;
            }
            self.shown.push((shown.kind.name, shown.line.clone()));
            Some((shown.kind.ty, self.shown.len() as u32))
        }
        fn instead(&mut self, refused: &Shown) -> Vec<Shown> {
            if refused.kind.name != "tip" {
                return Vec::new();
            }
            refused
                .line
                .split('-')
                .map(|half| one("card", half))
                .collect()
        }
        fn clear(&mut self, _: u32, id: u32) {
            self.cleared.push(id);
        }
    }

    /// The lines shown by a step every second for `seconds`, each with its second.
    fn run(
        notices: &mut Notices,
        feed: &mut Fake,
        start: Instant,
        seconds: u64,
    ) -> Vec<(u64, String)> {
        let mut made = Vec::new();
        for second in 0..seconds {
            let before = feed.shown.len();
            notices.step(feed, start + Duration::from_secs(second));
            let new = feed.shown[before..].iter();
            made.extend(new.map(|(_, line)| (second, line.clone())));
        }
        made
    }

    #[test]
    fn a_text_with_room_is_shown_at_once_and_a_long_one_part_by_part_in_order() {
        let (mut notices, mut feed) = (Notices::default(), Fake::default());
        notices.show(&mut feed, "toast", ("", "short"), Some(3.0));
        assert_eq!(feed.shown.len(), 1);
        notices.show(&mut feed, "toast", ("", "one two three"), Some(3.0));
        // A short one does not wait for the parts.
        notices.show(&mut feed, "toast", ("", "news"), Some(3.0));
        assert_eq!(feed.shown.len(), 2);
        let made = run(&mut notices, &mut feed, Instant::now(), 20);
        let made: Vec<(u64, &str)> = made.iter().map(|(at, line)| (*at, line.as_str())).collect();
        assert_eq!(made, [(0, "one"), (4, "two"), (8, "three")]);
    }

    #[test]
    fn with_help_off_every_word_of_a_tip_comes_at_the_right() {
        let mut feed = Fake {
            help_off: true,
            ..Fake::default()
        };
        let mut notices = Notices::default();
        notices.show(&mut feed, "tip", ("", "whole"), None);
        assert_eq!(feed.shown, [("card", "whole".to_owned())]);
        notices.show(&mut feed, "tip", ("", "a-b"), Some(1.0));
        notices.show(&mut feed, "tip", ("", "c-d e"), Some(1.0));
        let made = run(&mut notices, &mut feed, Instant::now(), 20);
        let lines: Vec<&str> = made.iter().map(|(_, line)| line.as_str()).collect();
        assert_eq!(lines, ["a", "b", "c", "d", "e"]);
        assert!(feed.shown.iter().all(|(kind, _)| *kind == "card"));
    }

    #[test]
    fn taking_a_kind_down_takes_its_parts_that_wait() {
        let (mut notices, mut feed) = (Notices::default(), Fake::default());
        let start = Instant::now();
        notices.show(&mut feed, "toast", ("", "one two"), Some(5.0));
        notices.show(&mut feed, "card", ("", "three four"), Some(5.0));
        notices.step(&mut feed, start);
        notices.clear(&mut feed, Some("toast"));
        assert_eq!(feed.cleared, [1]);
        notices.step(&mut feed, start);
        assert_eq!(feed.shown.last().unwrap().1, "three");
        notices.clear(&mut feed, None);
        assert_eq!(feed.cleared, [1, 2]);
        assert!(run(&mut notices, &mut feed, start, 20).is_empty());
    }
}
