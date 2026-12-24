// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The overlay as the input poll and the frame share it: each poll decides whether it is open, and
//! tells its host.

use std::time::{Duration, Instant};

use romevi_nui::social::ipc::Input as Word;

use super::club::Settings;
use super::desk::Desk;
use super::hands::{Hands, Poll};
use super::link::Link;
use super::rule::Rule;
use crate::pages::host::KEY_CODE;

/// How long the notice of a new message, or of what went wrong, shows.
pub(super) const NOTICE_FOR: Duration = Duration::from_secs(5);

/// The overlay as the input poll and the frame share it.
pub(super) struct Overlay {
    pub(super) rule: Rule,
    pub(super) hands: Hands,
    /// The input goes to it as of the last poll.
    pub(super) has_input: bool,
    /// The cover of a switch between servers was up when last told.
    pub(super) covered: bool,
    /// The state its host was told to draw for.
    told: Option<bool>,
    /// A host ran since the opening under way began.
    hosted: bool,
    /// The host's count of "close asked" when it was opened.
    closes: u32,
    /// When the last poll came, and what the pad's cursor has moved less than a pixel.
    polled: Option<Instant>,
    moved: (f32, f32),
    /// The notice of its own, and until when it shows.
    pub(super) notice: Option<(String, Instant)>,
}

impl Overlay {
    pub(super) const fn new() -> Self {
        Self {
            rule: Rule::new(),
            hands: Hands::new(),
            has_input: false,
            covered: false,
            told: None,
            hosted: false,
            closes: 0,
            polled: None,
            moved: (0.0, 0.0),
            notice: None,
        }
    }

    /// Another host runs, or none: nothing it was told holds any more.
    pub(super) fn new_host(&mut self) {
        self.told = None;
        self.closes = 0;
        self.hands.new_host();
    }

    /// Open or closed, by the poll, the host's own wish, and whether there is a host.
    pub(super) fn decide(
        &mut self,
        poll: &Poll,
        settings: &Settings,
        link: Option<&Link>,
        now: Instant,
    ) {
        let key = poll
            .keys
            .iter()
            .any(|value| value & KEY_CODE == settings.key);
        let was_opening = self.rule.opening();
        self.rule
            .poll(key, poll.pad.holds(settings.pad_buttons), poll.front, now);
        match link {
            Some(link) => {
                let closes = link.picture.0.closes();
                if self.rule.opening() && !was_opening {
                    self.closes = closes;
                } else if self.rule.open() && self.closes != closes {
                    self.rule.close(now);
                }
            }
            None if self.rule.open() => self.rule.lost(),
            None => {}
        }
        if !self.rule.opening() {
            self.hosted = false;
            return;
        }
        let ended = self.hosted && link.is_none();
        self.hosted |= link.is_some();
        if ended {
            tracing::warn!("overlay: its host ended before it drew");
            self.rule.lost();
        }
        if ended || self.rule.gave_up(self.hosted, now) {
            tracing::warn!("overlay: its picture did not come");
            self.notice = Some(("ROME VI did not open".to_owned(), now + NOTICE_FOR));
        }
    }

    /// Tell the host what changed: whether it is wanted, the frame's size, and the input while
    /// it is open.
    pub(super) fn tell(
        &mut self,
        poll: &Poll,
        settings: &Settings,
        link: Option<&Link>,
        now: Instant,
        desk: &dyn Desk,
    ) {
        let step = self.polled.replace(now).map_or(Duration::ZERO, |before| {
            now.saturating_duration_since(before)
        });
        let (open, wanted) = (self.rule.open(), self.rule.wanted());
        let mut words = Vec::new();
        if wanted {
            words.extend(self.hands.resized(poll));
        }
        if self.told != Some(wanted) && (wanted || self.told.is_some()) {
            self.told = Some(wanted);
            words.push(Word::Shown { open: wanted });
        }
        if open && !self.has_input {
            self.hands.opened(poll);
        } else if !open && self.has_input {
            words.extend(self.hands.closed(poll));
        }
        self.has_input = open;
        if open {
            words.extend(self.steer(poll, step, desk));
            words.extend(self.hands.changes(poll, settings.key, || desk.clipboard()));
        }
        if let Some(link) = link {
            for word in words {
                link.say(word);
            }
        }
    }

    /// The pad's sticks: the cursor moved on the screen, where the next poll finds it, and the
    /// page scrolled.
    fn steer(&mut self, poll: &Poll, step: Duration, desk: &dyn Desk) -> Option<Word> {
        if !poll.front {
            return None;
        }
        let (x, y) = poll.pad.moves(step, poll.size.1);
        let (x, y) = (self.moved.0 + x, self.moved.1 + y);
        self.moved = (x.fract(), y.fract());
        let (right, down) = (x.trunc() as i32, y.trunc() as i32);
        if (right, down) != (0, 0) {
            desk.move_cursor(right, down);
        }
        let delta = poll.pad.scrolls(step);
        (delta != 0.0).then_some(Word::Wheel { delta })
    }
}
