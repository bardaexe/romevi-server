// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The overlay as the input poll and the frame share it: each poll decides whether it is open, and
//! tells its host.

use std::time::{Duration, Instant};

use romevi_nui::social::{
    PICTURE_COMPACT, PICTURE_OPEN,
    ipc::{Cursor, Input as Word},
};

use super::club::Settings;
use super::desk::Desk;
use super::hands::{Hands, Poll};
use super::link::Link;
use super::opening::{Done, Hand, Opening, State, Why, buttons, handle, over};
use super::rule::{Rule, View};
use crate::pages::host::{KEY_CODE, LEFT_BUTTON};

/// The overlay as the input poll and the frame share it.
pub(super) struct Overlay {
    pub(super) rule: Rule,
    pub(super) hands: Hands,
    /// The input goes to it as of the last poll ...
    pub(super) has_input: bool,
    /// ... and on to its page.
    page_has_input: bool,
    /// The cover of a switch between servers was up when last told.
    pub(super) covered: bool,
    /// The state its host was told to draw for.
    told: Option<bool>,
    /// The press the next five are of ([`Rule::since`]).
    since: Option<Instant>,
    /// A host ran since then.
    hosted: bool,
    /// A host ran already.
    warm: bool,
    /// The host's count of "close asked" when it was opened.
    closes: Option<u32>,
    /// Why it failed.
    why: Option<Why>,
    /// The button of a failure that Enter presses.
    chosen: usize,
    /// The cursor over its place.
    pub(super) cursor: Cursor,
    /// What its last picture was of: the full overlay or the compact one.
    pub(super) of: u32,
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
            page_has_input: false,
            covered: false,
            told: None,
            since: None,
            hosted: false,
            warm: false,
            closes: None,
            why: None,
            chosen: 0,
            cursor: Cursor::Arrow,
            of: PICTURE_OPEN,
            polled: None,
            moved: (0.0, 0.0),
            notice: None,
        }
    }

    /// Another host runs, or none: nothing it was told holds any more.
    pub(super) fn new_host(&mut self) {
        self.told = None;
        self.closes = None;
        self.hands.new_host();
    }

    /// Open or closed, by the poll, the host's own wish, and whether there is a host.
    pub(super) fn decide(
        &mut self,
        poll: &Poll,
        settings: &Settings,
        link: Option<&Link>,
        now: Instant,
        desk: &dyn Desk,
    ) {
        let key = poll
            .keys
            .iter()
            .any(|value| value & KEY_CODE == settings.key);
        self.rule
            .poll(key, poll.pad.holds(settings.pad_buttons), poll.front, now);
        self.begin(link.is_some(), desk);
        match link {
            Some(link) if self.rule.wanted() => {
                let closes = link.picture.0.closes();
                let before = *self.closes.get_or_insert(closes);
                if self.rule.open() && before != closes {
                    self.rule.close(now);
                }
            }
            None if self.rule.open() => self.rule.lost(),
            _ => {}
        }
        if !self.rule.opening() {
            return;
        }
        let ended = self.hosted && link.is_none();
        self.hosted |= link.is_some();
        if ended {
            self.fail(Why::Ended);
        } else if self.rule.late(self.hosted, now) {
            self.fail(Why::Late);
        }
    }

    /// What holds for one press is forgotten with the next.
    fn begin(&mut self, host: bool, desk: &dyn Desk) {
        let since = self.rule.since();
        if self.since == since {
            return;
        }
        self.since = since;
        self.closes = None;
        self.hosted = false;
        if since.is_some() {
            self.warm = host;
            self.why = None;
            self.rule.still = desk.still();
        }
    }

    /// The opening under way has failed.
    pub(super) fn fail(&mut self, why: Why) {
        tracing::warn!("overlay: it did not open: {why:?}");
        self.rule.fail();
        self.why = Some(why);
        self.chosen = 0;
    }

    /// Its host has a picture of the open overlay: of the full one or the compact one (`of`).
    pub(super) fn drawn(&mut self, of: u32, now: Instant) {
        if let Some(took) = self.rule.ready(now) {
            let host = if self.warm {
                "its host ran already"
            } else {
                "its host was started for it"
            };
            tracing::info!("overlay: open after {} ms ({host})", took.as_millis());
        }
        if self.rule.open() {
            self.of = of;
        }
    }

    /// Its place, of which a frame shows `view`, while it waits for `waits_for`.
    pub(super) fn opening(
        &self,
        view: View,
        settings: &Settings,
        waits_for: State,
        now: Instant,
    ) -> Opening {
        Opening {
            share: view.share,
            since: self.since.unwrap_or(now),
            state: self.why.clone().map_or(waits_for, State::Failed),
            page: view.page,
            compact: if view.page > 0.0 {
                self.of == PICTURE_COMPACT
            } else {
                settings.compact
            },
            still: self.rule.still,
            chosen: self.chosen,
            key_name: settings.key_name.clone(),
        }
    }

    /// The player's input while its page is not there: it closes, or tries again.
    pub(super) fn handle(
        &mut self,
        poll: &Poll,
        settings: &Settings,
        waits_for: State,
        now: Instant,
    ) {
        if !self.rule.has_input() || self.rule.open() {
            return;
        }
        let failed = self.rule.failed();
        let place = if failed { self.rule.view(now) } else { None };
        let buttons = place
            .and_then(|view| buttons(&self.opening(view, settings, waits_for, now), poll.size));
        let (pressed, moved) = self.hands.pressed(poll);
        let hand = Hand {
            clicked: pressed.contains(&LEFT_BUTTON),
            pressed: &pressed,
            over: over(buttons.as_ref().map_or(&[], |both| &both[..]), poll.pointer),
            moved,
        };
        self.cursor = match hand.over {
            Some(_) => Cursor::Hand,
            None => Cursor::Arrow,
        };
        match handle(&hand, failed, &mut self.chosen) {
            Done::Nothing => {}
            Done::Again => self.rule.open_now(now),
            Done::Close => self.rule.close(now),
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
        let has_input = self.rule.has_input();
        if has_input && !self.has_input {
            self.hands.waits(poll);
            self.cursor = Cursor::Arrow;
        } else if !has_input && self.has_input {
            words.extend(self.hands.closed(poll));
        }
        if open && !self.page_has_input {
            self.hands.opened(poll);
        }
        (self.has_input, self.page_has_input) = (has_input, open);
        let scrolled = has_input.then(|| self.steer(poll, step, desk)).flatten();
        if open {
            words.extend(scrolled);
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
