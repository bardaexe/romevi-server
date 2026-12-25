// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the overlay's parts share in the game: its settings, its host's link, what the launcher is
//! asked for, and the overlay itself; and what a poll, a frame and an answer of the launcher's do
//! with them.

use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use romevi_nui::social::{
    PICTURE_CLOSED, PICTURE_COMPACT, PICTURE_OPEN,
    ipc::{Cursor, Input},
};

use super::desk::Desk;
use super::hands::Poll;
use super::link::Link;
use super::opening::{Opening, State, Why};
use super::overlay::Overlay;
use super::{Share, Shown, lock};

/// How long the notice of a new message shows.
const NOTICE_FOR: Duration = Duration::from_secs(5);

/// The key that opens it when the launcher says none: Home (its virtual key).
pub(super) const DEFAULT_KEY: u32 = 0x24;
const DEFAULT_KEY_NAME: &str = "Home";

/// The player's settings of it, and how many messages wait, as the launcher says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Settings {
    pub(super) key: u32,
    pub(super) key_name: String,
    /// The pad's buttons that open it when held together; 0 for none.
    pub(super) pad_buttons: u32,
    pub(super) unread: u32,
    /// The overlay is the compact one.
    pub(super) compact: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            key: DEFAULT_KEY,
            key_name: DEFAULT_KEY_NAME.to_owned(),
            pad_buttons: 0,
            unread: 0,
            compact: false,
        }
    }
}

/// What the launcher is asked for.
#[derive(Clone, Copy, Default)]
pub(super) struct Asked {
    /// The host is to run.
    pub(super) start: bool,
    /// The game's frame.
    pub(super) size: (u32, u32),
}

pub(super) struct Social {
    /// The launcher has the overlay.
    on: AtomicBool,
    /// A launcher answers this game.
    launcher: AtomicBool,
    pub(super) overlay: Mutex<Overlay>,
    link: Mutex<Option<Arc<Link>>>,
    settings: Mutex<Option<Settings>>,
    /// The number of the last answer ([`Social::pressed_elsewhere`]); none before the first.
    pressed: Mutex<Option<u64>>,
    asked: Mutex<Asked>,
    wake: Condvar,
}

impl Social {
    pub(super) const fn new() -> Self {
        Self {
            on: AtomicBool::new(false),
            launcher: AtomicBool::new(false),
            overlay: Mutex::new(Overlay::new()),
            link: Mutex::new(None),
            settings: Mutex::new(None),
            pressed: Mutex::new(None),
            asked: Mutex::new(Asked {
                start: false,
                size: (0, 0),
            }),
            wake: Condvar::new(),
        }
    }

    pub(super) fn poll(&self, poll: &Poll, now: Instant, desk: &dyn Desk) -> Share {
        if !self.on.load(Ordering::Acquire) {
            return Share::rest();
        }
        let settings = lock(&self.settings).clone().unwrap_or_default();
        let link = self.link();
        let waits_for = self.waits_for(link.is_some());
        let mut overlay = lock(&self.overlay);
        overlay.decide(poll, &settings, link.as_deref(), now, desk);
        if overlay.has_input {
            overlay.handle(poll, &settings, waits_for, now);
        }
        self.ask(overlay.rule.opening() && link.is_none(), poll.size);
        overlay.tell(poll, &settings, link.as_deref(), now, desk);
        if overlay.has_input {
            let page = link.filter(|_| overlay.rule.open());
            return Share::Overlay(
                page.map_or(overlay.cursor, |link| Cursor::of(link.picture.0.cursor())),
            );
        }
        let withheld = overlay.hands.keeps(poll, settings.key);
        Share::Rest {
            keys: withheld.then(|| overlay.hands.rest(poll, settings.key)),
            withheld,
        }
    }

    /// Whether the cover of a switch between servers is up: as it goes up the overlay closes, so the
    /// player sees where they go. They may open it again under the cover.
    pub(super) fn cover(&self, up: bool, now: Instant) {
        let mut overlay = lock(&self.overlay);
        if up && !overlay.covered {
            overlay.rule.close(now);
        }
        overlay.covered = up;
    }

    pub(super) fn shown(&self, now: Instant, hidden: bool) -> Option<Shown> {
        if !self.on.load(Ordering::Acquire) {
            return None;
        }
        let link = self.link()?;
        let mut overlay = lock(&self.overlay);
        let latest = link.picture.0.peek().filter(|picture| picture.visible);
        let latest = latest.map(|picture| picture.state);
        if let Some(of) = latest.filter(|of| matches!(*of, PICTURE_OPEN | PICTURE_COMPACT)) {
            overlay.drawn(of, now);
        }
        let picture = Arc::clone(&link.picture);
        if let Some(view) = overlay.rule.view(now) {
            return (view.page > 0.0).then_some(Shown {
                picture,
                of: overlay.of,
                fresh: overlay.rule.open(),
                share: view.share,
                over: view.page,
                still: overlay.rule.still,
            });
        }
        (latest == Some(PICTURE_CLOSED) && !hidden).then_some(Shown {
            picture,
            of: PICTURE_CLOSED,
            fresh: true,
            share: 1.0,
            over: 1.0,
            still: overlay.rule.still,
        })
    }

    pub(super) fn presented(&self) {
        if self.on.load(Ordering::Acquire)
            && let Some(link) = self.link()
            && link.picture.0.frames_wanted()
        {
            link.say(Input::Frame {
                at: romevi_nui::shm::clock(),
            });
        }
    }

    pub(super) fn notice(&self, now: Instant) -> Option<[String; 2]> {
        if !self.on.load(Ordering::Acquire) {
            return None;
        }
        let overlay = lock(&self.overlay);
        let (words, until) = overlay.notice.as_ref()?;
        (now < *until && !overlay.rule.has_input()).then(|| [words.clone(), String::new()])
    }

    /// The overlay's place until its page covers it; none (and no work) while it is closed.
    pub(super) fn opening(&self, now: Instant) -> Option<Opening> {
        if !self.on.load(Ordering::Acquire) {
            return None;
        }
        let waits_for = self.waits_for(self.link().is_some());
        let mut overlay = lock(&self.overlay);
        let view = overlay.rule.view(now)?;
        if view.covered {
            return None;
        }
        let settings = lock(&self.settings).clone().unwrap_or_default();
        Some(overlay.opening(view, &settings, waits_for, now))
    }

    /// What an opening waits for now, with a host (`runs`) or without.
    fn waits_for(&self, runs: bool) -> State {
        match (runs, self.launcher.load(Ordering::Acquire)) {
            (true, _) => State::Page,
            (false, true) => State::Host,
            (false, false) => State::Launcher,
        }
    }

    pub(super) fn has_host(&self) -> bool {
        self.link().is_some()
    }

    /// The running host's link; none once it stopped reading.
    fn link(&self) -> Option<Arc<Link>> {
        lock(&self.link).clone().filter(|link| !link.is_broken())
    }

    /// The link as last opened, broken or not: a host's names are opened once.
    pub(super) fn known_link(&self) -> Option<Arc<Link>> {
        lock(&self.link).clone()
    }

    pub(super) fn set_link(&self, link: Option<Arc<Link>>) {
        *lock(&self.link) = link;
        lock(&self.overlay).new_host();
    }

    pub(super) fn set_settings(&self, settings: Settings, now: Instant) {
        let before = lock(&self.settings).replace(settings.clone());
        let more = before.is_none_or(|before| settings.unread > before.unread);
        // Its host, once it runs, says it itself.
        if more && settings.unread > 0 && self.link().is_none() {
            let (count, key) = (settings.unread, &settings.key_name);
            let messages = if count == 1 { "message" } else { "messages" };
            let words = format!("{count} new {messages} - {key}");
            lock(&self.overlay).notice = Some((words, now + NOTICE_FOR));
        }
        self.launcher.store(true, Ordering::Release);
        self.on.store(true, Ordering::Release);
    }

    /// The player pressed something outside the game that the overlay shows, `times` so far: it opens
    /// when that grew. The first number a launcher says opens nothing, nor a smaller one (another
    /// launcher's).
    pub(super) fn pressed_elsewhere(&self, times: u64, now: Instant) {
        let before = lock(&self.pressed).replace(times);
        if before.is_some_and(|before| times > before) {
            lock(&self.overlay).rule.open_now(now);
        }
    }

    /// The launcher could not start the host: an opening has failed, and says why.
    pub(super) fn troubled(&self, why: String) {
        let mut overlay = lock(&self.overlay);
        if overlay.rule.opening() {
            tracing::warn!("overlay: its host cannot be started: {why}");
            overlay.fail(Why::Said(why));
        }
    }

    /// No launcher answers: its key works, as the last one said it.
    pub(super) fn without_a_launcher(&self) {
        // The next one counts for itself.
        *lock(&self.pressed) = None;
        self.launcher.store(false, Ordering::Release);
        self.set_link(None);
        self.on.store(true, Ordering::Release);
    }

    /// This launcher has none: as if there were no such thing.
    pub(super) fn off(&self) {
        self.set_link(None);
        self.on.store(false, Ordering::Release);
    }

    pub(super) fn asked(&self) -> Asked {
        *lock(&self.asked)
    }

    /// Ask the launcher for its host (`start`), at once when that is new.
    fn ask(&self, start: bool, size: (u32, u32)) {
        let mut asked = lock(&self.asked);
        let news = start && !asked.start;
        *asked = Asked { start, size };
        if news {
            self.wake.notify_all();
        }
    }

    /// Wait `time` before the launcher is asked again; less when the player wants the overlay.
    pub(super) fn rest(&self, time: Duration) {
        let asked = lock(&self.asked);
        if !asked.start {
            let _ = self
                .wake
                .wait_timeout_while(asked, time, |asked| !asked.start);
        } else {
            let _ = self.wake.wait_timeout(asked, time);
        }
    }
}
