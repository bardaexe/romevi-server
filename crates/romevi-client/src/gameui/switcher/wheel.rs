// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The switcher without its game: the entries, which one is highlighted, and what the player's
//! buttons do. Held, the key shows it for as long as it is down, and letting go chooses the character
//! the player moved to; pressed shortly, or opened by a script, it stays until a choice or a way out.
//! The key never moves the highlight: the story's button for switching does ([`Buttons::next`]).

use std::time::{Duration, Instant};

use romevi_session::gameui::switcher::{Entry, Left};

/// A key let go sooner than this was pressed, not held.
const HELD_FOR: Duration = Duration::from_millis(350);

/// The player's buttons this frame: the switcher's key while it is down, the others as they go
/// down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Buttons {
    pub(super) key: bool,
    pub(super) previous: bool,
    pub(super) next: bool,
    pub(super) accept: bool,
    pub(super) back: bool,
}

/// What the server hears of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Told {
    Opened,
    Closed(Left, Option<u32>),
}

/// How it is on screen.
#[derive(Clone, Copy, Debug)]
struct Up {
    since: Instant,
    /// The key that opened it is still down.
    held: bool,
    /// The player moved the highlight: letting go of the key chooses.
    moved: bool,
}

/// The switcher's entries and whether it is up.
#[derive(Default)]
pub(super) struct Wheel {
    entries: Vec<Entry>,
    highlight: usize,
    up: Option<Up>,
    /// The key was down last frame.
    key: bool,
    /// A script asked for it and it could not come up yet.
    asked: bool,
    /// Whom a script wants highlighted once it comes up, by the server's number.
    start: Option<u32>,
}

impl Wheel {
    pub(super) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Whether it is up with its key held down, so that letting go chooses.
    pub(super) fn held(&self) -> bool {
        self.up.is_some_and(|up| up.held)
    }

    /// The highlighted entry's place, while it is up.
    pub(super) fn highlighted(&self) -> Option<usize> {
        self.up.map(|_| self.highlight)
    }

    /// The entries are these now: the highlight stays on its character while that one is there.
    pub(super) fn set(&mut self, entries: Vec<Entry>) {
        let on = self.entries.get(self.highlight).map(|entry| entry.key);
        self.entries = entries;
        self.highlight = self
            .entries
            .iter()
            .position(|entry| Some(entry.key) == on)
            .unwrap_or_else(|| self.highlight.min(self.entries.len().saturating_sub(1)));
        self.asked &= !self.entries.is_empty();
    }

    /// A script's word: show it, or take it down.
    pub(super) fn ask(&mut self, open: bool) {
        self.asked = open;
        if !open {
            self.up = None;
        }
    }

    /// A script's word: the highlight goes to `key`, or starts there.
    pub(super) fn select(&mut self, key: u32) {
        if self.up.is_none() {
            self.start = Some(key);
        } else if let Some(place) = self.entries.iter().position(|entry| entry.key == key) {
            self.highlight = place;
        }
    }

    /// Where the highlight is, or would come up.
    pub(super) fn around(&self) -> usize {
        self.highlighted().unwrap_or_else(|| self.beginning())
    }

    fn beginning(&self) -> usize {
        let place = |of: &dyn Fn(&Entry) -> bool| self.entries.iter().position(of);
        self.start
            .and_then(|key| place(&|entry| entry.key == key))
            .or_else(|| place(&|entry| entry.current))
            .unwrap_or(0)
    }

    /// One frame: `may` when nothing of the game's stands in its way.
    pub(super) fn step(&mut self, now: Instant, buttons: Buttons, may: bool) -> Option<Told> {
        let pressed = buttons.key && !self.key;
        self.key = buttons.key;
        let Some(up) = self.up else {
            return self.come_up(now, pressed, may);
        };
        if !may || self.entries.is_empty() {
            return self.close(Left::Game);
        }
        self.asked = false;
        if up.held && !buttons.key {
            // A quick press with a move in it was a whole switch, however short.
            if up.moved {
                return self.choose().or_else(|| self.close(Left::Player));
            }
            if now.saturating_duration_since(up.since) >= HELD_FOR {
                return self.close(Left::Player);
            }
            self.up = Some(Up { held: false, ..up });
        }
        if buttons.back || (pressed && !up.held) {
            return self.close(Left::Player);
        }
        if buttons.accept {
            return self.choose();
        }
        let count = self.entries.len();
        if buttons.next {
            self.highlight = (self.highlight + 1) % count;
        } else if buttons.previous {
            self.highlight = (self.highlight + count - 1) % count;
        }
        if let Some(up) = &mut self.up {
            up.moved |= buttons.next || buttons.previous;
        }
        None
    }

    /// It comes up when its key went down or a script asked, and there is something to show.
    fn come_up(&mut self, now: Instant, pressed: bool, may: bool) -> Option<Told> {
        if !may || self.entries.is_empty() || !(pressed || self.asked) {
            return None;
        }
        self.asked = false;
        self.highlight = self.beginning();
        self.start = None;
        self.up = Some(Up {
            since: now,
            held: pressed,
            moved: false,
        });
        Some(Told::Opened)
    }

    /// The highlighted character chosen, when it may be.
    fn choose(&mut self) -> Option<Told> {
        let entry = self.entries.get(self.highlight)?;
        if !entry.open() {
            return None;
        }
        let key = entry.key;
        self.up = None;
        Some(Told::Closed(Left::Chosen, Some(key)))
    }

    fn close(&mut self, left: Left) -> Option<Told> {
        self.up = None;
        Some(Told::Closed(left, None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: u32) -> Entry {
        Entry {
            key,
            name: format!("Character {key}"),
            line: String::new(),
            look: None,
            picture: None,
            locked: None,
            current: false,
        }
    }

    fn with(keys: &[u32]) -> Wheel {
        let mut wheel = Wheel::default();
        wheel.set(keys.iter().copied().map(entry).collect());
        wheel
    }

    const NONE: Buttons = Buttons {
        key: false,
        previous: false,
        next: false,
        accept: false,
        back: false,
    };
    const KEY: Buttons = Buttons { key: true, ..NONE };
    const NEXT: Buttons = Buttons { next: true, ..NONE };
    const ACCEPT: Buttons = Buttons {
        accept: true,
        ..NONE
    };

    #[test]
    fn with_no_entries_neither_the_key_nor_a_script_opens_it() {
        let now = Instant::now();
        let mut wheel = Wheel::default();
        assert_eq!(wheel.step(now, KEY, true), None);
        wheel.ask(true);
        assert_eq!(wheel.step(now, NONE, true), None);
        assert_eq!(wheel.highlighted(), None);
    }

    #[test]
    fn held_it_goes_when_the_key_does_with_the_highlighted_character() {
        let now = Instant::now();
        let mut wheel = with(&[1, 2]);
        assert_eq!(wheel.step(now, KEY, true), Some(Told::Opened));
        let next = Buttons { next: true, ..KEY };
        assert_eq!(wheel.step(now, next, true), None);
        let chosen = Told::Closed(Left::Chosen, Some(2));
        assert_eq!(wheel.step(now + HELD_FOR, NONE, true), Some(chosen));
    }

    #[test]
    fn let_go_on_who_the_player_is_it_only_closes() {
        let now = Instant::now();
        let mut wheel = with(&[1, 2]);
        let mut entries = wheel.entries().to_vec();
        entries[1].current = true;
        wheel.set(entries);
        wheel.step(now, KEY, true);
        assert_eq!(wheel.highlighted(), Some(1), "it starts on the current one");
        let closed = Told::Closed(Left::Player, None);
        assert_eq!(wheel.step(now + HELD_FOR, NONE, true), Some(closed));
    }

    #[test]
    fn pressed_shortly_it_stays_until_a_choice() {
        let now = Instant::now();
        let mut wheel = with(&[1, 2, 3]);
        wheel.step(now, KEY, true);
        assert_eq!(wheel.step(now, NONE, true), None);
        assert!(!wheel.held());
        for _ in 0..4 {
            wheel.step(now, NEXT, true);
        }
        assert_eq!(wheel.highlighted(), Some(1), "around the end");
        let chosen = Told::Closed(Left::Chosen, Some(2));
        assert_eq!(wheel.step(now, ACCEPT, true), Some(chosen));
        // The same key closes it too.
        wheel.step(now, KEY, true);
        wheel.step(now, NONE, true);
        let closed = Told::Closed(Left::Player, None);
        assert_eq!(wheel.step(now, KEY, true), Some(closed));
    }

    #[test]
    fn the_key_alone_never_moves_the_highlight_nor_chooses() {
        let now = Instant::now();
        let mut wheel = with(&[1, 2, 3]);
        wheel.step(now, KEY, true);
        for frame in 1..5 {
            assert_eq!(wheel.step(now + HELD_FOR * frame, KEY, true), None);
            assert_eq!(wheel.highlighted(), Some(0));
        }
        // Let go where nobody moved it: nobody is chosen, though the first one could be.
        let closed = Told::Closed(Left::Player, None);
        assert_eq!(wheel.step(now + HELD_FOR * 5, NONE, true), Some(closed));
        // Pressed shortly and once more, it closes without a move.
        wheel.step(now, KEY, true);
        wheel.step(now, NONE, true);
        assert_eq!(wheel.highlighted(), Some(0));
        assert_eq!(wheel.step(now, KEY, true), Some(closed));
    }

    #[test]
    fn held_with_a_move_it_chooses_however_quickly_it_is_let_go() {
        let now = Instant::now();
        let mut wheel = with(&[1, 2]);
        wheel.step(now, KEY, true);
        assert!(wheel.held());
        wheel.step(now, Buttons { next: true, ..KEY }, true);
        let chosen = Told::Closed(Left::Chosen, Some(2));
        assert_eq!(wheel.step(now + HELD_FOR / 4, NONE, true), Some(chosen));
        assert!(!wheel.held());
    }

    #[test]
    fn a_script_moves_the_highlight_or_says_where_it_starts() {
        let now = Instant::now();
        let mut wheel = with(&[1, 2, 3]);
        wheel.select(3);
        assert_eq!((wheel.highlighted(), wheel.around()), (None, 2));
        wheel.ask(true);
        wheel.step(now, NONE, true);
        assert_eq!(wheel.highlighted(), Some(2));
        wheel.select(2);
        assert_eq!(wheel.highlighted(), Some(1));
        wheel.select(9);
        assert_eq!(wheel.highlighted(), Some(1), "nobody of that number");
        // What a script highlights is not chosen by letting go of the key.
        wheel.ask(false);
        wheel.select(3);
        wheel.step(now, KEY, true);
        let closed = Told::Closed(Left::Player, None);
        assert_eq!(wheel.step(now + HELD_FOR, NONE, true), Some(closed));
        // Only the next time: then it starts on who the player is again.
        wheel.ask(false);
        wheel.ask(true);
        wheel.step(now, NONE, true);
        assert_eq!(wheel.highlighted(), Some(0));
    }

    #[test]
    fn a_locked_character_is_not_chosen() {
        let now = Instant::now();
        let mut wheel = with(&[1]);
        let mut entries = wheel.entries().to_vec();
        entries[0].locked = Some("In prison".to_owned());
        wheel.set(entries);
        wheel.ask(true);
        wheel.step(now, NONE, true);
        assert_eq!(wheel.step(now, ACCEPT, true), None);
        assert_eq!(wheel.highlighted(), Some(0), "it stays up");
    }

    #[test]
    fn entries_taken_away_while_it_is_up_move_the_highlight_and_the_last_closes_it() {
        let now = Instant::now();
        let mut wheel = with(&[1, 2, 3]);
        wheel.ask(true);
        wheel.step(now, NONE, true);
        wheel.step(now, NEXT, true);
        wheel.set(vec![entry(2), entry(3)]);
        assert_eq!(wheel.highlighted(), Some(0), "still on character 2");
        wheel.set(vec![entry(3)]);
        assert_eq!(wheel.highlighted(), Some(0));
        wheel.set(Vec::new());
        let closed = Told::Closed(Left::Game, None);
        assert_eq!(wheel.step(now, NONE, true), Some(closed));
    }

    #[test]
    fn asked_for_behind_a_menu_it_comes_when_the_menu_goes() {
        let now = Instant::now();
        let mut wheel = with(&[1]);
        wheel.ask(true);
        assert_eq!(wheel.step(now, NONE, false), None);
        assert_eq!(wheel.step(now, NONE, true), Some(Told::Opened));
        // A menu over it takes it down for good.
        let closed = Told::Closed(Left::Game, None);
        assert_eq!(wheel.step(now, NONE, false), Some(closed));
        assert_eq!(wheel.step(now, NONE, true), None);
        // And a script's close is not told back.
        wheel.ask(true);
        wheel.step(now, NONE, true);
        wheel.ask(false);
        assert_eq!(wheel.step(now, NONE, true), None);
        assert_eq!(wheel.highlighted(), None);
    }
}
