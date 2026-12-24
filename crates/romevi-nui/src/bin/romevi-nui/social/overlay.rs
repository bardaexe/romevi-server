// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The overlay's state and one turn of its loop.

use romevi_nui::{
    launch::steps::Steps,
    shm::Shared,
    social::{
        events::Events,
        frame,
        ipc::{FromSocial, Input},
        repeat::{Pace, Repeat},
        state::State,
        web,
    },
};
use servo::{Preferences, WebResourceLoad};
use std::sync::mpsc::RecvTimeoutError;

use super::super::*;
use super::page::{Clipboard, Page};
use super::words::{Said, Words};

pub(super) struct Overlay {
    servo: Servo,
    pub(super) canvas: Canvas,
    pub(super) page: Rc<Page>,
    clipboard: Rc<Clipboard>,
    hands: Hands,
    /// The key held down, pressed again by itself.
    repeat: Repeat,
    /// The game's frame, which the input's places are of.
    frame: (u32, u32),
    pub(super) state: State,
    /// The mouse buttons the page was told are down.
    pressed: BTreeSet<u8>,
    /// The pointer is on the overlay, and not on the game beside the compact one.
    over: bool,
    pub(super) events: Events<WebResourceLoad>,
    /// Files asked of the launcher, and the loads waiting for them.
    pub(super) files: BTreeMap<u64, (WebResourceLoad, String)>,
    /// Calls the launcher has not answered yet.
    pub(super) calls: BTreeMap<u64, WebResourceLoad>,
    pub(super) next: u64,
    pub(super) outbox: Vec<FromSocial>,
    /// Addresses already said to be refused (once each in the log).
    pub(super) refused: BTreeSet<String>,
    /// The steps of its start, until its first picture.
    starting: Option<Steps>,
    /// When the last picture was handed over.
    pictured: Option<Instant>,
    stats: Option<Stats>,
}

/// How long the closed overlay, with nothing moving on it, rests between two turns: a word of the
/// game's or the launcher's wakes it at once.
const ASLEEP: Duration = Duration::from_millis(25);
/// It falls asleep this long after its last picture.
const AWAKE_FOR: Duration = Duration::from_millis(500);

/// The launcher starts the host with this set to 1 when the player's overlay is the compact one.
const COMPACT: &str = "ROMEVI_OVERLAY_COMPACT";

/// The engine's preferences for the overlay: the servers' pages', and what the launcher's own
/// page is drawn with, which stays off for theirs.
fn preferences() -> Preferences {
    Preferences {
        layout_css_font_variations_enabled: true,
        layout_css_backdrop_filter_enabled: true,
        layout_css_aspect_ratio_enabled: true,
        dom_intersection_observer_enabled: true,
        dom_fontface_enabled: true,
        dom_visual_viewport_enabled: true,
        ..engine::preferences()
    }
}

impl Overlay {
    pub(super) fn new(picture: Shared, size: (u32, u32), mut steps: Steps) -> Result<Self, String> {
        let (width, height) = frame::fit(size.0, size.1);
        let context = drawing(width, height)?;
        let servo = ServoBuilder::default()
            .preferences(preferences())
            .event_loop_waker(Box::new(Waker))
            .build();
        steps.done("the engine");
        let (page, clipboard) = (Rc::new(Page::default()), Rc::new(Clipboard::default()));
        let mut state = State::default();
        if std::env::var(COMPACT).is_ok_and(|value| value == "1") {
            state.fold(true, Instant::now());
        }
        page.fold(state.compact());
        let address = web::URL
            .parse()
            .map_err(|error| format!("the overlay's address: {error}"))?;
        let webview = WebViewBuilder::new(&servo, context.clone())
            .delegate(page.clone())
            .clipboard_delegate(clipboard.clone())
            .user_content_manager(page.early(&servo))
            .url(address)
            .build();
        webview.show();
        webview.set_focused(true);
        Ok(Self {
            servo,
            canvas: Canvas::new(webview, context, picture),
            page,
            clipboard,
            hands: Hands::new(),
            repeat: Repeat::new(Pace::of_player()),
            frame: size,
            state,
            pressed: BTreeSet::new(),
            over: true,
            events: Events::default(),
            files: BTreeMap::new(),
            calls: BTreeMap::new(),
            next: 0,
            outbox: Vec::new(),
            refused: BTreeSet::new(),
            starting: Some(steps),
            pictured: None,
            stats: stats_wanted().then(Stats::default),
        })
    }

    /// One word of the game's: the player's input, or whether the overlay is wanted.
    fn input(&mut self, input: Input) {
        let now = Instant::now();
        if let Some(stats) = &mut self.stats {
            stats.input(now);
        }
        match input {
            Input::Shown { open } => {
                self.state.want(open, now);
                self.repeat.stop();
                self.lay_out();
                self.page.tell_state(&self.canvas.webview, open);
            }
            Input::Resize { width, height } => {
                self.frame = (width, height);
                self.lay_out();
            }
            Input::MouseMove { x, y } => self.point(x, y),
            Input::MouseButton { button, down } => self.click(button, down),
            Input::Wheel { delta } if self.over => self.hands.wheel(&self.canvas.webview, delta),
            Input::Wheel { .. } => {}
            Input::Key {
                key,
                down,
                text,
                paste,
            } => {
                if let Some(paste) = paste {
                    self.clipboard.give(paste);
                }
                self.repeat.key(key, down, text.as_deref(), now);
                let webview = &self.canvas.webview;
                self.hands.key(webview, key, (down, false), text.as_deref());
            }
        }
    }

    /// The page given the size of what it draws for.
    fn lay_out(&mut self) {
        let (width, height) = frame::size(self.state.small(), self.frame);
        let size = dpi::PhysicalSize::new(width, height);
        if self.canvas.context.size() != size {
            self.canvas.webview.resize(size);
            self.page.dirty.set(true);
        }
    }

    /// The player wants the open overlay compact, or full.
    pub(super) fn fold(&mut self, compact: bool) {
        if self.state.fold(compact, Instant::now()) {
            self.lay_out();
            self.page.fold(compact);
            self.page
                .tell_state(&self.canvas.webview, self.state.wanted());
        }
    }

    /// The pointer is at `x`, `y` of the game's frame. Beside the compact overlay it is the page's
    /// only while a button it was told of is held (a scroll bar dragged past the edge).
    fn point(&mut self, x: f32, y: f32) {
        let place = frame::place(self.state.small(), self.frame);
        self.over = !self.state.small() || place.holds(x, y);
        if !self.over && self.pressed.is_empty() {
            return;
        }
        let (x, y) = frame::on_picture(
            (x - place.x as f32, y - place.y as f32),
            (place.width, place.height),
            self.canvas.context.size().into(),
        );
        self.hands.point(&self.canvas.webview, x, y);
    }

    /// A mouse button: one pressed beside the overlay is nobody's, one the page was told of is let
    /// go wherever the pointer is.
    fn click(&mut self, button: u8, down: bool) {
        let told = if down {
            self.over && self.pressed.insert(button)
        } else {
            self.pressed.remove(&button)
        };
        if told {
            self.hands.button(&self.canvas.webview, button, down);
        }
    }

    /// The held key pressed again, when its time has come.
    fn press_again(&mut self) {
        if let Some((key, text)) = self.repeat.due(Instant::now()) {
            self.hands
                .key(&self.canvas.webview, key, (true, true), text.as_deref());
        }
    }

    /// Hand over the page's new picture, if there is one, as a picture of the state it is of.
    fn publish(&mut self) {
        if self.state.overdue(Instant::now()) {
            self.page.dirty.set(true);
        }
        if self.state.hands_over() && self.page.dirty.replace(false) {
            self.canvas.picture.set_state(self.state.picture());
            self.canvas.publish(&self.page.log, self.stats.as_mut());
            self.pictured();
        }
        self.canvas.picture.set_cursor(self.page.cursor() as u32);
    }

    /// A picture was handed over: the first that is of something ends the start, which is said.
    fn pictured(&mut self) {
        self.pictured = Some(Instant::now());
        if self.state.picture() == 0 {
            return;
        }
        if let Some(mut steps) = self.starting.take() {
            steps.done("its first picture");
            self.page
                .log
                .note(format!("the overlay started in {steps}"));
        }
    }

    /// What the host has to say to the launcher; `false` when it is gone.
    pub(super) fn tell(&mut self) -> bool {
        if let Some(note) = self.stats.as_mut().and_then(Stats::note) {
            self.page.log.note(note);
        }
        let copied = self.clipboard.copied();
        self.outbox
            .extend(copied.into_iter().map(|text| FromSocial::Copy { text }));
        let notes = self.page.log.take();
        self.outbox
            .extend(notes.into_iter().map(|text| FromSocial::Log { text }));
        say_all(&std::mem::take(&mut self.outbox))
    }

    /// Everything said to the host since the last look. `false` when the launcher said to quit or
    /// is gone.
    fn hear(&mut self, words: &Words) -> bool {
        while let Ok(said) = words.try_recv() {
            if !self.heard(said) {
                return false;
            }
        }
        true
    }

    fn heard(&mut self, said: Said) -> bool {
        match said {
            Said::Launcher(word, bytes) => return self.launcher(word, bytes),
            Said::Game(input) => self.input(input),
            Said::Gone => return false,
        }
        true
    }

    /// Rest until the next turn, or the next word. `false` when the launcher is gone.
    pub(super) fn rest(&mut self, words: &Words) -> bool {
        let quiet = self
            .pictured
            .is_some_and(|last| last.elapsed() >= AWAKE_FOR);
        let asleep = quiet && !self.state.wanted() && self.starting.is_none();
        match words.recv_timeout(if asleep { ASLEEP } else { TURN_REST }) {
            Ok(said) => self.heard(said),
            Err(RecvTimeoutError::Timeout) => true,
            Err(RecvTimeoutError::Disconnected) => false,
        }
    }

    /// One turn of the main loop. `false` when the launcher is gone.
    pub(super) fn turn(&mut self, words: &Words) -> bool {
        phase(Phase::Spin);
        self.servo.spin_event_loop();
        if self.page.loaded()
            && let Some(steps) = &mut self.starting
        {
            steps.done("the page");
        }
        phase(Phase::Serve);
        self.serve();
        phase(Phase::Messages);
        if !self.hear(words) {
            return false;
        }
        self.press_again();
        phase(Phase::Write);
        if !self.tell() {
            return false;
        }
        self.publish();
        // What came while the picture was made reaches the page in this turn.
        phase(Phase::Messages);
        if !self.hear(words) {
            return false;
        }
        phase(Phase::Spin);
        self.servo.spin_event_loop();
        true
    }
}
