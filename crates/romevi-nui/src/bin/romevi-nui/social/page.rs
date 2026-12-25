// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The overlay's page in the engine: what it loads and calls, answered; what it is told.

use romevi_nui::{
    social::{
        ipc::{Cursor, FromSocial, ToSocial},
        web::{self, Route},
    },
    web::{Answer, SMOOTH},
};
use servo::{
    ClipboardDelegate, ConsoleLogLevel, Cursor as EngineCursor, LoadStatus, NavigationRequest,
    PermissionRequest, Servo, StringRequest, UserContentManager, UserScript, WebResourceLoad,
    WebView, WebViewDelegate,
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use super::super::{Host, Notes};
use super::overlay::Overlay;

/// The most addresses said to be refused.
const MAX_REFUSED: usize = 64;
/// How often the page is asked whether its script still runs.
const ASK_EVERY: Duration = Duration::from_secs(1);

/// What the page finds in `window.romeviSocial` before its first script runs.
struct Early {
    content: Rc<UserContentManager>,
    script: RefCell<Rc<UserScript>>,
}

/// The page's state, set in it.
fn state(open: bool, compact: bool) -> String {
    format!("window.romeviSocial={{open:{open},compact:{compact}}};")
}

#[derive(Default)]
pub(super) struct Page {
    early: OnceCell<Early>,
    /// The page has loaded: it can be told things.
    ready: Cell<bool>,
    /// The engine has a new picture.
    pub(super) dirty: Cell<bool>,
    pub(super) log: Notes,
    loads: RefCell<Vec<WebResourceLoad>>,
    /// The state the page was last told of.
    open: Cell<bool>,
    compact: Cell<bool>,
    cursor: Cell<EngineCursor>,
    crashed: Cell<bool>,
    /// It has loaded since [`Page::loaded`] was asked.
    news: Cell<bool>,
    /// When the page was asked whether it runs, and has not answered since.
    asked: Rc<Cell<Option<Instant>>>,
    /// When it was last asked.
    asked_last: Cell<Option<Instant>>,
}

impl Page {
    /// The open overlay is the compact one, or the full one: what [`Page::tell_state`] says next.
    pub(super) fn fold(&self, compact: bool) {
        self.compact.set(compact);
    }

    /// What the page's view is made with, so that it knows its state from its first script on.
    pub(super) fn early(&self, servo: &Servo) -> Rc<UserContentManager> {
        let early = self.early.get_or_init(|| {
            let script: Rc<UserScript> = Rc::new(self.state().as_str().into());
            let content = Rc::new(UserContentManager::new(servo));
            content.add_script(Rc::clone(&script));
            content.add_script(Rc::new(SMOOTH.into()));
            Early {
                content,
                script: RefCell::new(script),
            }
        });
        Rc::clone(&early.content)
    }

    fn state(&self) -> String {
        state(self.open.get(), self.compact.get())
    }

    /// Tell the page whether the overlay is wanted open. One that is still loading finds it there,
    /// and is told again when it has loaded.
    pub(super) fn tell_state(&self, webview: &WebView, open: bool) {
        self.open.set(open);
        let state = self.state();
        if !self.ready.get()
            && let Some(early) = self.early.get()
        {
            let script: Rc<UserScript> = Rc::new(state.as_str().into());
            early.content.add_script(Rc::clone(&script));
            early.content.remove_script(early.script.replace(script));
        }
        let script = format!(
            "{state}window.dispatchEvent(new CustomEvent('romevi-social',\
             {{detail:window.romeviSocial}}))"
        );
        webview.evaluate_javascript(script, |_| {});
    }

    /// Whether the page has loaded: once.
    pub(super) fn loaded(&self) -> bool {
        self.news.replace(false)
    }

    /// The cursor's shape over the page now.
    pub(super) fn cursor(&self) -> Cursor {
        shape(self.cursor.get())
    }

    /// Whether the page is of no use any more: it crashed, or its script has not returned for
    /// `longest`, or it is `silent` ([`romevi_nui::social::state::State::silent`]). Said in the log.
    pub(super) fn lost(&self, webview: &WebView, longest: Duration, silent: bool) -> bool {
        if self.crashed.get() {
            return true;
        }
        if silent && self.ready.get() {
            self.log
                .note("the overlay's page does not say what it draws".into());
            return true;
        }
        let now = Instant::now();
        let since = |at: Instant| now.saturating_duration_since(at);
        if let Some(asked) = self.asked.get() {
            let hung = since(asked) >= longest;
            if hung {
                self.log.note("the overlay's page stopped answering".into());
            }
            return hung;
        }
        if self.ready.get()
            && self
                .asked_last
                .get()
                .is_none_or(|at| since(at) >= ASK_EVERY)
        {
            self.asked.set(Some(now));
            self.asked_last.set(Some(now));
            let answered = Rc::clone(&self.asked);
            webview.evaluate_javascript("1", move |_| answered.set(None));
        }
        false
    }
}

impl WebViewDelegate for Page {
    fn notify_new_frame_ready(&self, _webview: WebView) {
        self.dirty.set(true);
    }
    fn notify_load_status_changed(&self, webview: WebView, status: LoadStatus) {
        if matches!(status, LoadStatus::Complete) {
            self.news.set(!self.ready.replace(true));
            self.tell_state(&webview, self.open.get());
        }
    }
    fn notify_cursor_changed(&self, _webview: WebView, cursor: EngineCursor) {
        self.cursor.set(cursor);
    }
    fn show_console_message(&self, _webview: WebView, level: ConsoleLogLevel, message: String) {
        if matches!(level, ConsoleLogLevel::Warn | ConsoleLogLevel::Error) {
            self.log.note(format!("overlay {level:?}: {message}"));
        }
    }
    fn notify_crashed(&self, _webview: WebView, reason: String, _backtrace: Option<String>) {
        self.log
            .note(format!("the overlay's page crashed: {reason}"));
        self.crashed.set(true);
    }
    fn load_web_resource(&self, _webview: WebView, load: WebResourceLoad) {
        self.loads.borrow_mut().push(load);
    }
    fn request_navigation(&self, _webview: WebView, request: NavigationRequest) {
        if web::may_navigate(request.url.as_str()) {
            request.allow();
        } else {
            request.deny();
        }
    }
    /// Camera, microphone, place, notifications, anything else that asks: no.
    fn request_permission(&self, _webview: WebView, request: PermissionRequest) {
        request.deny();
    }
}

/// The engine's cursor as one of the shapes the game is asked for.
fn shape(cursor: EngineCursor) -> Cursor {
    use EngineCursor as Engine;
    match cursor {
        Engine::Pointer => Cursor::Hand,
        Engine::Text | Engine::VerticalText => Cursor::Text,
        Engine::Move | Engine::AllScroll | Engine::Grab | Engine::Grabbing => Cursor::Move,
        Engine::EResize | Engine::WResize | Engine::EwResize | Engine::ColResize => {
            Cursor::Horizontal
        }
        Engine::NResize | Engine::SResize | Engine::NsResize | Engine::RowResize => {
            Cursor::Vertical
        }
        Engine::NotAllowed | Engine::NoDrop => Cursor::Forbidden,
        _ => Cursor::Arrow,
    }
}

/// The overlay's clipboard. What the player copies goes to the launcher, which puts it on their
/// own; what they paste came from the game with the keys that said so, and is given once: the
/// page can ask for the player's clipboard at no other time.
#[derive(Default)]
pub(super) struct Clipboard {
    paste: RefCell<String>,
    copied: RefCell<Vec<String>>,
}

impl Clipboard {
    /// The player pressed Control and V with `text` on their clipboard.
    pub(super) fn give(&self, text: String) {
        *self.paste.borrow_mut() = text;
    }

    /// What was copied since the last call.
    pub(super) fn copied(&self) -> Vec<String> {
        self.copied.take()
    }
}

impl ClipboardDelegate for Clipboard {
    fn get_text(&self, _webview: WebView, request: StringRequest) {
        request.success(self.paste.take());
    }
    fn set_text(&self, _webview: WebView, text: String) {
        self.copied.borrow_mut().push(text);
    }
}

impl Overlay {
    /// Answer what the page asked to load since the last turn, or pass it on.
    pub(super) fn serve(&mut self) {
        for load in self.page.loads.take() {
            self.answer(load);
        }
        for (load, count) in self.events.due(Instant::now()) {
            Host::respond(load, web::changes(count));
        }
    }

    fn answer(&mut self, load: WebResourceLoad) {
        let request = load.request();
        let route = web::route(
            request.method.as_str(),
            request.url.as_str(),
            (request.is_for_main_frame, request.is_redirect),
            |name| {
                let value = request.headers.get(name)?;
                value.to_str().ok().map(str::to_owned)
            },
        );
        match route {
            // Not intercepted: the engine goes on.
            Route::Engine | Route::Web => drop(load),
            Route::Blocked => {
                self.note_refused(load.request().url.as_str().to_owned());
                Host::block(load);
            }
            Route::File { path } => {
                let id = self.number();
                self.outbox.push(FromSocial::Read {
                    id,
                    path: path.clone(),
                });
                self.files.insert(id, (load, path));
            }
            Route::Call { name, args } => {
                let id = self.number();
                self.outbox.push(FromSocial::Call { id, name, args });
                self.calls.insert(id, load);
            }
            Route::Events { after } => self.events.asked(load, after, Instant::now()),
            Route::Shown { open } => {
                if self.state.told(open) {
                    self.page.dirty.set(true);
                }
                Host::respond(load, web::done());
            }
            Route::Compact { compact } => {
                self.fold(compact);
                Host::respond(load, web::done());
            }
            Route::Close => {
                self.canvas.picture.ask_close();
                Host::respond(load, web::done());
            }
            Route::Refused { status, why } => Host::respond(load, Answer::text(status, why)),
        }
    }

    /// Say once in the log that the page may not reach the site of `url`.
    fn note_refused(&mut self, url: String) {
        let site = url.split('/').take(3).collect::<Vec<_>>().join("/");
        if self.refused.len() < MAX_REFUSED && self.refused.insert(site.clone()) {
            self.page
                .log
                .note(format!("the overlay may not reach {site}"));
        }
    }

    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// One word of the launcher's (a file's bytes with its line). `false` when it said to quit.
    pub(super) fn launcher(&mut self, word: ToSocial, bytes: Option<Vec<u8>>) -> bool {
        match word {
            ToSocial::File { id, .. } => {
                if let Some((load, path)) = self.files.remove(&id) {
                    Host::respond(load, web::file(&path, bytes));
                }
            }
            ToSocial::Reply { id, ok, body } => {
                if let Some(load) = self.calls.remove(&id) {
                    Host::respond(load, web::reply(ok, &body));
                }
            }
            ToSocial::Changed => self.events.changed(),
            ToSocial::Quit => return false,
        }
        true
    }
}
