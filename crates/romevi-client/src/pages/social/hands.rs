// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's input while the overlay is open, as words for its host, and what the game does
//! not get when it closes. Decided from what each poll holds, which is given.

use std::collections::{BTreeMap, BTreeSet};

use romevi_nui::social::ipc::Input;

use crate::pages::host::Pad;
use crate::pages::host::{KEY_CODE, LEFT_BUTTON, MIDDLE_BUTTON, RIGHT_BUTTON, scrolled, typed};

/// Virtual keys: Control (either, left, right), Alt (the same), V and F4.
const CONTROL: [u32; 3] = [0x11, 0xa2, 0xa3];
const ALT: [u32; 3] = [0x12, 0xa4, 0xa5];
const V: u32 = 0x56;
const F4: u32 = 0x73;

/// What one poll holds.
#[derive(Clone, Copy, Default)]
pub(in crate::pages) struct Poll<'a> {
    /// The keys and mouse buttons held, as the runtime gives them.
    pub(in crate::pages) keys: &'a [u32],
    /// The game is in front and nothing of the runtime's own is over it.
    pub(in crate::pages) front: bool,
    pub(in crate::pages) pointer: (i32, i32),
    pub(in crate::pages) size: (u32, u32),
    pub(in crate::pages) wheel: i32,
    pub(in crate::pages) pad: Pad,
}

/// Whether one of `keys` is held.
fn holds(held: &BTreeMap<u32, Option<char>>, keys: &[u32]) -> bool {
    keys.iter().any(|key| held.contains_key(key))
}

pub(in crate::pages) struct Hands {
    /// The keys and buttons the host was told are down, with what each types.
    held: BTreeMap<u32, Option<char>>,
    /// Keys held since before the overlay opened: the game's, not the overlay's, until let go.
    before: BTreeSet<u32>,
    /// What the last poll held while its page was not there ([`Self::waits`]).
    seen: BTreeSet<u32>,
    pointer: (i32, i32),
    size: (u32, u32),
    /// Keys, buttons and the pad held when the overlay closed: not the game's until let go.
    kept: BTreeSet<u32>,
    kept_pad: bool,
}

impl Hands {
    pub(in crate::pages) const fn new() -> Self {
        Self {
            held: BTreeMap::new(),
            before: BTreeSet::new(),
            seen: BTreeSet::new(),
            pointer: (-1, -1),
            size: (0, 0),
            kept: BTreeSet::new(),
            kept_pad: false,
        }
    }

    /// The player asks for the overlay with this poll: what is held now does nothing in its place.
    pub(in crate::pages) fn waits(&mut self, poll: &Poll) {
        self.seen = waiting(poll);
        self.pointer = poll.pointer;
    }

    /// The keys and buttons pressed since the last poll while its page is not there, and whether the
    /// pointer moved.
    pub(in crate::pages) fn pressed(&mut self, poll: &Poll) -> (Vec<u32>, bool) {
        if !poll.front {
            return (Vec::new(), false);
        }
        let down = waiting(poll);
        let pressed = down.difference(&self.seen).copied().collect();
        self.seen = down;
        let moved = self.pointer != poll.pointer;
        self.pointer = poll.pointer;
        (pressed, moved)
    }

    /// The overlay's page is there from this poll on: what is held now stays out of it.
    pub(super) fn opened(&mut self, poll: &Poll) {
        self.before = codes(poll);
        self.pointer = (-1, -1);
        self.held.clear();
    }

    /// A new host: it knows no size yet.
    pub(super) fn new_host(&mut self) {
        self.size = (0, 0);
        self.held.clear();
    }

    /// The game's frame, when the host has not been told of this size.
    pub(super) fn resized(&mut self, poll: &Poll) -> Option<Input> {
        let (width, height) = poll.size;
        if width == 0 || height == 0 || self.size == poll.size {
            return None;
        }
        self.size = poll.size;
        Some(Input::Resize { width, height })
    }

    /// What changed since the last poll of the open overlay, in the host's words. `key` is the
    /// overlay's own key, which its page does not get; `clipboard` reads the player's, and is
    /// asked only when they press Control and V.
    pub(super) fn changes(
        &mut self,
        poll: &Poll,
        key: u32,
        clipboard: impl FnOnce() -> Option<String>,
    ) -> Vec<Input> {
        let mut out = Vec::new();
        let (x, y) = poll.pointer;
        if poll.front && x >= 0 && y >= 0 && self.pointer != poll.pointer {
            self.pointer = poll.pointer;
            out.push(Input::MouseMove {
                x: x as f32,
                y: y as f32,
            });
        }
        let delta = scrolled(poll.wheel);
        if poll.front && delta != 0.0 {
            out.push(Input::Wheel { delta });
        }
        let down = codes(poll);
        self.before.retain(|code| down.contains(code));
        let mut held: BTreeMap<u32, Option<char>> = if poll.front {
            poll.keys
                .iter()
                .map(|value| (value & KEY_CODE, typed(*value)))
                .chain(poll.pad.pressed().map(|code| (code, None)))
                .filter(|(code, _)| *code != 0 && *code != key && !self.before.contains(code))
                .collect()
        } else {
            BTreeMap::new()
        };
        // Alt and F4 close the game; the page is not told of it.
        if holds(&held, &ALT) {
            held.remove(&F4);
        }
        out.extend(self.released(&held));
        let pasting = holds(&held, &CONTROL) && !holds(&held, &ALT);
        let mut clipboard = Some(clipboard);
        for (code, text) in &held {
            if !self.held.contains_key(code) {
                let paste = (*code == V && pasting)
                    .then(|| clipboard.take())
                    .flatten()
                    .and_then(|read| read());
                out.push(word(*code, true, *text, paste));
            }
        }
        self.held = held;
        out
    }

    /// The words that let go of what is not in `held` any more.
    fn released(&self, held: &BTreeMap<u32, Option<char>>) -> Vec<Input> {
        self.held
            .iter()
            .filter(|(code, _)| !held.contains_key(code))
            .map(|(code, text)| word(*code, false, *text, None))
            .collect()
    }

    /// The overlay closes with this poll: the words that let go of all it held, so that no key
    /// stays down in it, and what is held now is kept from the game until it is let go.
    pub(super) fn closed(&mut self, poll: &Poll) -> Vec<Input> {
        let released = self.released(&BTreeMap::new());
        self.held.clear();
        self.kept = codes(poll);
        self.kept_pad = poll.pad.touched();
        released
    }

    /// The keys the overlay takes from everything else while it is closed: its own `key`, always,
    /// and what was held when it closed, until let go. True when any is held.
    pub(super) fn keeps(&mut self, poll: &Poll, key: u32) -> bool {
        let down = codes(poll);
        self.kept.retain(|code| down.contains(code));
        self.kept_pad &= poll.pad.touched();
        self.kept_pad || !self.kept.is_empty() || down.contains(&key)
    }

    /// The poll's keys without those the overlay takes ([`Self::keeps`]).
    pub(super) fn rest(&self, poll: &Poll, key: u32) -> Vec<u32> {
        poll.keys
            .iter()
            .copied()
            .filter(|value| {
                let code = value & KEY_CODE;
                code != key && !self.kept.contains(&code)
            })
            .collect()
    }
}

/// The virtual keys and buttons a poll holds, the pad's as the ones they stand for.
fn codes(poll: &Poll) -> BTreeSet<u32> {
    poll.keys
        .iter()
        .map(|value| value & KEY_CODE)
        .chain(poll.pad.pressed())
        .filter(|code| *code != 0)
        .collect()
}

/// The same while the overlay's page is not there: the pad's buttons are keys then.
fn waiting(poll: &Poll) -> BTreeSet<u32> {
    let keys = poll.keys.iter().map(|value| value & KEY_CODE);
    keys.chain(poll.pad.chooses())
        .filter(|code| *code != 0)
        .collect()
}

fn word(code: u32, down: bool, text: Option<char>, paste: Option<String>) -> Input {
    let button = match code {
        LEFT_BUTTON => 0,
        MIDDLE_BUTTON => 1,
        RIGHT_BUTTON => 2,
        _ => {
            return Input::Key {
                key: code,
                down,
                text: text.map(String::from),
                paste,
            };
        }
    };
    Input::MouseButton { button, down }
}

#[cfg(test)]
mod tests;
