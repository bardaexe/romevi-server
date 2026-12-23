// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The overlay's state and one turn of its loop.

use romevi_nui::{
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
    pub(super) events: Events<WebResourceLoad>,
    /// Files asked of the launcher, and the loads waiting for them.
    pub(super) files: BTreeMap<u64, (WebResourceLoad, String)>,
    /// Calls the launcher has not answered yet.
    pub(super) calls: BTreeMap<u64, WebResourceLoad>,
    pub(super) next: u64,
    pub(super) outbox: Vec<FromSocial>,
    /// Addresses already said to be refused (once each in the log).
    pub(super) refused: BTreeSet<String>,
    stats: Option<Stats>,
}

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
    pub(super) fn new(picture: Shared, size: (u32, u32)) -> Result<Self, String> {
        let (width, height) = frame::fit(size.0, size.1);
        let context = drawing(width, height)?;
        let servo = ServoBuilder::default()
            .preferences(preferences())
            .event_loop_waker(Box::new(Waker))
            .build();
        let (page, clipboard) = (Rc::new(Page::default()), Rc::new(Clipboard::default()));
        let address = web::URL
            .parse()
            .map_err(|error| format!("the overlay's address: {error}"))?;
        let webview = WebViewBuilder::new(&servo, context.clone())
            .delegate(page.clone())
            .clipboard_delegate(clipboard.clone())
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
            state: State::default(),
            events: Events::default(),
            files: BTreeMap::new(),
            calls: BTreeMap::new(),
            next: 0,
            outbox: Vec::new(),
            refused: BTreeSet::new(),
            stats: stats_wanted().then(Stats::default),
        })
    }

    /// One word of the game's: the player's input, or whether the overlay is wanted.
    fn input(&mut self, input: Input) {
        let now = Instant::now();
        if let Some(stats) = &mut self.stats {
            stats.input(now);
        }
        let webview = &self.canvas.webview;
        match input {
            Input::Shown { open } => {
                self.state.want(open, now);
                self.repeat.stop();
                self.page.tell_state(webview, open);
            }
            Input::Resize { width, height } => {
                self.frame = (width, height);
                let (width, height) = frame::fit(width, height);
                let size = dpi::PhysicalSize::new(width, height);
                if self.canvas.context.size() != size {
                    webview.resize(size);
                    self.page.dirty.set(true);
                }
            }
            Input::MouseMove { x, y } => {
                let size = self.canvas.context.size();
                let (x, y) = frame::on_picture((x, y), self.frame, (size.width, size.height));
                self.hands.point(webview, x, y);
            }
            Input::MouseButton { button, down } => self.hands.button(webview, button, down),
            Input::Wheel { delta } => self.hands.wheel(webview, delta),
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
                self.hands.key(webview, key, (down, false), text.as_deref());
            }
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
        if self.page.dirty.replace(false) {
            self.canvas.picture.set_state(self.state.picture());
            self.canvas.publish(&self.page.log, self.stats.as_mut());
        }
        self.canvas.picture.set_cursor(self.page.cursor() as u32);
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
            match said {
                Said::Launcher(word, bytes) => {
                    if !self.launcher(word, bytes) {
                        return false;
                    }
                }
                Said::Game(input) => self.input(input),
                Said::Gone => return false,
            }
        }
        true
    }

    /// One turn of the main loop. `false` when the launcher is gone.
    pub(super) fn turn(&mut self, words: &Words) -> bool {
        phase(Phase::Spin);
        self.servo.spin_event_loop();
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
