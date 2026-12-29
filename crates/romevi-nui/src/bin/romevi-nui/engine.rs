// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The engine's side of the host: Servo's delegates, the host's state, and what it does for
//! the pages (scripts, requests and their answers, files, sound).

use romevi_nui::{
    audio, console, guard,
    ipc::FromHost,
    keys,
    web::{self, Answer, Pages, Route},
};
use servo::{
    ClipboardDelegate, ConsoleLogLevel, EventLoopWaker, JSValue, LoadStatus, NavigationRequest,
    PermissionRequest, Preferences, StringRequest, WebResourceLoad, WebResourceRequest,
    WebResourceResponse, WebView, WebViewDelegate,
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, VecDeque},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use super::*;

/// HTTP's "Not Found": the answer to a file of a view that closed meanwhile.
const STATUS_NOT_FOUND: u16 = 404;

/// Wakes the main loop when the engine has something for it: one word for all that comes before the
/// loop looks.
#[derive(Clone)]
pub(super) struct Waker {
    say: Arc<dyn Fn() + Send + Sync>,
    said: Arc<AtomicBool>,
}

impl Waker {
    /// `say` puts a word where the loop waits.
    pub(super) fn new(say: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            say: Arc::new(say),
            said: Arc::default(),
        }
    }

    /// The loop looks at what the engine has: the next word is a new one.
    pub(super) fn heard(&self) {
        self.said.store(false, Ordering::Release);
    }
}

impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }
    fn wake(&self) {
        if !self.said.swap(true, Ordering::AcqRel) {
            (self.say)();
        }
    }
}

#[derive(Default)]
pub(super) struct Delegate {
    /// The frame holder finished loading: frames can be added.
    pub(super) ready: Cell<bool>,
    /// The engine has a new picture.
    pub(super) dirty: Cell<bool>,
    pub(super) log: Notes,
    /// What the pages ask to load, for the host to answer ([`Host::serve`]).
    pub(super) loads: RefCell<VecDeque<WebResourceLoad>>,
    /// The pages shown: where frames may go.
    pub(super) pages: Rc<RefCell<Pages>>,
    /// Pages that stopped answering, by resource.
    pub(super) hung: RefCell<Vec<String>>,
    /// What pages said of the keys they had, a line each ([`keys::Presses::said`]).
    pub(super) keyed: RefCell<Vec<String>>,
    /// Every console line of the pages goes to the log, not only warnings and errors.
    pub(super) everything: bool,
}

/// The pages' clipboard: theirs alone. They copy and paste among themselves; the player's own
/// clipboard is never read or written.
#[derive(Default)]
pub(super) struct Clipboard(pub(super) RefCell<String>);

impl ClipboardDelegate for Clipboard {
    fn clear(&self, _webview: WebView) {
        self.0.borrow_mut().clear();
    }
    fn get_text(&self, _webview: WebView, request: StringRequest) {
        request.success(self.0.borrow().clone());
    }
    fn set_text(&self, _webview: WebView, text: String) {
        *self.0.borrow_mut() = text;
    }
}

/// The most notes kept for the log between two turns; the rest are dropped.
const MAX_NOTES: usize = 64;

/// What goes to the log with the loop's next words.
#[derive(Default)]
pub(super) struct Notes(RefCell<Vec<String>>);

impl Notes {
    pub(super) fn note(&self, text: String) {
        let mut notes = self.0.borrow_mut();
        if notes.len() < MAX_NOTES {
            notes.push(text);
        }
    }

    pub(super) fn take(&self) -> Vec<String> {
        self.0.take()
    }
}

impl Delegate {
    pub(super) fn note(&self, text: String) {
        self.log.note(text);
    }
}

impl WebViewDelegate for Delegate {
    fn notify_new_frame_ready(&self, _webview: WebView) {
        self.dirty.set(true);
    }
    fn notify_load_status_changed(&self, _webview: WebView, status: LoadStatus) {
        if matches!(status, LoadStatus::Complete) {
            self.ready.set(true);
        }
    }
    fn show_console_message(&self, _webview: WebView, level: ConsoleLogLevel, message: String) {
        let level = match level {
            ConsoleLogLevel::Error => "error",
            ConsoleLogLevel::Warn => "warning",
            _ if !self.everything => return,
            _ => "says",
        };
        self.note(console::line(level, &message));
    }
    fn notify_crashed(&self, _webview: WebView, reason: String, _backtrace: Option<String>) {
        self.note(format!("a page crashed: {reason}"));
    }
    fn load_web_resource(&self, _webview: WebView, load: WebResourceLoad) {
        self.loads.borrow_mut().push_back(load);
    }
    fn request_navigation(&self, _webview: WebView, request: NavigationRequest) {
        if self.pages.borrow().may_navigate(request.url.as_str()) {
            request.allow();
        } else {
            self.note(format!("a page may not go to {}", request.url.as_str()));
            request.deny();
        }
    }
    /// Camera, microphone, place, notifications, anything else that asks: no.
    fn request_permission(&self, _webview: WebView, request: PermissionRequest) {
        request.deny();
    }
}

pub(super) struct Host {
    pub(super) servo: Servo,
    /// The screen's pages: one view, a frame for each resource's page.
    pub(super) canvas: Canvas,
    /// When the canvas's frames start.
    pub(super) frames: Rc<Frames>,
    /// The resources whose page has the player's hands.
    pub(super) focused: BTreeSet<String>,
    pub(super) waker: Waker,
    pub(super) delegate: Rc<Delegate>,
    pub(super) pages: Rc<RefCell<Pages>>,
    /// The pages drawn into the world, a view each.
    pub(super) views: Views,
    /// The version of each resource's page shown.
    pub(super) versions: BTreeMap<String, String>,
    /// What to tell the game.
    pub(super) outbox: Vec<FromHost>,
    /// Files asked of the game, and the loads waiting for them: the load, the view it is
    /// for (`None`: the screen's), the resource and the path.
    pub(super) files: BTreeMap<u64, (WebResourceLoad, Option<u32>, String, String)>,
    /// Callbacks sent to the server, and the loads waiting for its answer.
    pub(super) calls: BTreeMap<u64, (WebResourceLoad, Instant)>,
    pub(super) next: u64,
    /// Sites already said to be refused (once each in the log).
    pub(super) refused: BTreeSet<String>,
    /// What to tell the frame holder once it has loaded.
    pub(super) scripts: VecDeque<String>,
    pub(super) hands: Hands,
    /// The key presses sent to each page.
    pub(super) presses: keys::Presses,
    /// The pages' sound level, for the thread that sets it ([`sound`]).
    pub(super) sound: mpsc::Sender<audio::Level>,
    /// How long making the pictures took (`ROMEVI_NUI_STATS=1`: said every 5 seconds).
    pub(super) stats: Option<Stats>,
}

/// Where the time of the pictures went since the last word on it.
#[derive(Default)]
pub(super) struct Stats {
    /// What the pictures are of, before the word on them (empty: the screen's pages).
    pub(super) label: String,
    pub(super) since: Option<Instant>,
    pub(super) pictures: u32,
    pub(super) paint: Duration,
    pub(super) read: Duration,
    pub(super) convert: Duration,
    pub(super) write: Duration,
    /// The longest turn of the main loop.
    pub(super) longest_turn: Duration,
    /// When input was handed to the engine and no picture has been handed over since.
    pub(super) input: Option<Instant>,
    /// From input to the next picture handed over: how many, in all, and the longest.
    pub(super) to_picture: (u32, Duration, Duration),
}

impl Stats {
    /// A turn of the main loop took `time`.
    pub(super) fn turned(&mut self, time: Duration) {
        self.longest_turn = self.longest_turn.max(time);
    }

    /// Input was handed to the engine at `at`; the first since the last picture is kept.
    pub(super) fn input(&mut self, at: Instant) {
        self.input.get_or_insert(at);
    }

    /// A picture was handed over at `at`: the time since the input before it is counted.
    pub(super) fn pictured(&mut self, at: Instant) {
        if let Some(input) = self.input.take() {
            let waited = at.saturating_duration_since(input);
            let (count, total, longest) = &mut self.to_picture;
            *count += 1;
            *total += waited;
            *longest = (*longest).max(waited);
        }
    }

    pub(super) fn note(&mut self) -> Option<String> {
        let since = *self.since.get_or_insert_with(Instant::now);
        if since.elapsed() < Duration::from_secs(5) {
            return None;
        }
        let label = std::mem::take(&mut self.label);
        let taken = std::mem::take(self);
        self.since = Some(Instant::now());
        self.label.clone_from(&label);
        let each =
            |total: Duration| total.as_secs_f64() * 1000.0 / f64::from(taken.pictures.max(1));
        let milliseconds = |time: Duration| time.as_secs_f64() * 1000.0;
        let (inputs, waited, longest) = taken.to_picture;
        // The views' pictures get no input: their line says nothing of it.
        let loop_numbers = if label.is_empty() {
            format!(
                "; longest turn of the loop {:.1} ms; input to picture {}",
                milliseconds(taken.longest_turn),
                if inputs == 0 {
                    "-".to_owned()
                } else {
                    format!(
                        "{:.1}/{:.1} ms (average/longest)",
                        milliseconds(waited) / f64::from(inputs),
                        milliseconds(longest)
                    )
                }
            )
        } else {
            String::new()
        };
        Some(format!(
            "{label}pictures: {:.1} a second; each: painting {:.1} ms, reading back {:.1} ms, \
             converting {:.1} ms, handing over {:.1} ms{loop_numbers}",
            f64::from(taken.pictures) / since.elapsed().as_secs_f64(),
            each(taken.paint),
            each(taken.read),
            each(taken.convert),
            each(taken.write),
        ))
    }
}

/// Sets the pages' sound level (this process's Windows audio session) on a thread of its own,
/// which Windows audio wants. The last level is set again every second: a page's first sound,
/// or a new default output, makes a session that was not there before.
pub(super) fn sound() -> mpsc::Sender<audio::Level> {
    let (sender, levels) = mpsc::channel::<audio::Level>();
    std::thread::spawn(move || {
        let _com = audio::Com::new();
        let mut level = None;
        loop {
            match levels.recv_timeout(Duration::from_secs(1)) {
                Ok(next) => level = Some(next),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            if let Some(level) = level {
                let _ = audio::set(level);
            }
        }
    });
    sender
}

impl Host {
    pub(super) fn run(&mut self, script: String) {
        self.scripts.push_back(script);
        self.flush();
    }

    pub(super) fn flush(&mut self) {
        self.views.flush();
        if !self.delegate.ready.get() {
            return;
        }
        while let Some(script) = self.scripts.pop_front() {
            let delegate = Rc::clone(&self.delegate);
            self.canvas
                .webview
                .evaluate_javascript(script, move |result| {
                    if let Err(error) = result {
                        delegate.note(format!("the frame holder refused a call: {error:?}"));
                    }
                });
        }
    }

    /// Answer a load with `answer`.
    pub(super) fn respond(load: WebResourceLoad, answer: Answer) {
        let mut headers = http::HeaderMap::new();
        for (name, value) in answer.headers {
            if let Ok(value) = http::HeaderValue::from_str(&value) {
                headers.insert(name, value);
            }
        }
        let status = http::StatusCode::from_u16(answer.status)
            .unwrap_or(http::StatusCode::INTERNAL_SERVER_ERROR);
        let url = load.request().url.clone().into_url();
        let response = WebResourceResponse::new(url)
            .headers(headers)
            .status_code(status)
            .status_message(
                status
                    .canonical_reason()
                    .unwrap_or("Status")
                    .as_bytes()
                    .to_vec(),
            );
        let mut intercepted = load.intercept(response);
        if !answer.body.is_empty() {
            intercepted.send_body_data(answer.body);
        }
        intercepted.finish();
    }

    /// Refuse a load outright: the page sees a network error.
    pub(super) fn block(load: WebResourceLoad) {
        let url = load.request().url.clone().into_url();
        load.intercept(WebResourceResponse::new(url)).cancel();
    }

    /// Every load the pages asked for since the last turn: the screen's, then each view's.
    pub(super) fn serve(&mut self) {
        let loads: Vec<WebResourceLoad> = self.delegate.loads.borrow_mut().drain(..).collect();
        let pages = Rc::clone(&self.pages);
        self.serve_loads(loads, &pages.borrow(), None);
        for (view, loads, pages) in self.views.loads() {
            self.serve_loads(loads, &pages.borrow(), Some(view));
        }
        // The server did not answer in time.
        let late: Vec<u64> = self
            .calls
            .iter()
            .filter(|(_, (_, since))| since.elapsed() > CALLBACK_TIMEOUT)
            .map(|(id, _)| *id)
            .collect();
        for id in late {
            if let Some((load, _)) = self.calls.remove(&id) {
                Self::respond(
                    load,
                    Answer::json(
                        504,
                        &serde_json::json!({"error": "the server did not answer"}),
                    ),
                );
            }
        }
    }

    /// Answer `loads` of the pages `pages` hold: those of view `view`, or the screen's (`None`).
    fn serve_loads(&mut self, loads: Vec<WebResourceLoad>, pages: &Pages, view: Option<u32>) {
        for load in loads {
            let request = load.request();
            let url = request.url.as_str().to_owned();
            match route_of(request, pages) {
                // Not intercepted: the engine goes on.
                Route::Engine | Route::Web => drop(load),
                Route::Blocked => {
                    let site = url.split('/').take(3).collect::<Vec<_>>().join("/");
                    if self.refused.len() < 64 && self.refused.insert(site.clone()) {
                        self.delegate.note(format!(
                            "a page may not reach {site} (only the sites its manifest lists in \
                             `ui_sites`, over https)"
                        ));
                    }
                    Self::block(load);
                }
                Route::Root => Self::respond(
                    load,
                    Answer::new(
                        200,
                        "text/html; charset=utf-8",
                        web::ROOT.as_bytes().to_vec(),
                    ),
                ),
                Route::Refused { status, why } => Self::respond(load, Answer::text(status, why)),
                Route::File { resource, path } => {
                    self.next += 1;
                    self.outbox.push(FromHost::Read {
                        id: self.next,
                        resource: resource.clone(),
                        path: path.clone(),
                    });
                    self.files.insert(self.next, (load, view, resource, path));
                }
                Route::Callback {
                    resource,
                    name,
                    body,
                } => {
                    self.next += 1;
                    self.outbox.push(FromHost::Callback {
                        resource,
                        name,
                        id: self.next,
                        body,
                        view,
                    });
                    self.calls.insert(self.next, (load, Instant::now()));
                }
            }
        }
    }

    /// The file the game read for a page (`None`: there is none). A view closed since has none.
    pub(super) fn file(&mut self, id: u64, bytes: Option<Vec<u8>>) {
        if let Some((load, view, resource, path)) = self.files.remove(&id) {
            let pages = match view {
                None => Some(Rc::clone(&self.pages)),
                Some(view) => self.views.pages(view),
            };
            let answer = match pages {
                Some(pages) => pages.borrow().file(&resource, &path, bytes),
                None => Answer::text(STATUS_NOT_FOUND, "the view is closed"),
            };
            Self::respond(load, answer);
        }
    }

    /// Once a second: ask which pages stopped answering. (That the host runs, the heartbeat
    /// says: [`heartbeat`].)
    pub(super) fn tick(&mut self) {
        for resource in self.delegate.hung.borrow_mut().drain(..) {
            if self.versions.contains_key(&resource) {
                self.outbox.push(FromHost::Hung {
                    resource,
                    view: None,
                });
            }
        }
        let hung = self.views.tick();
        self.outbox.extend(hung);
        self.watch_connections();
        let keyed = self.delegate.keyed.take();
        for said in keyed.iter().filter_map(|line| self.presses.said(line)) {
            self.delegate.note(said);
        }
        if self.delegate.ready.get() {
            let delegate = Rc::clone(&self.delegate);
            self.canvas
                .webview
                .evaluate_javascript("__nui.keys()", move |result| {
                    if let Ok(JSValue::String(lines)) = result {
                        let lines = lines.lines().map(str::to_owned);
                        delegate.keyed.borrow_mut().extend(lines);
                    }
                });
            let delegate = Rc::clone(&self.delegate);
            self.canvas
                .webview
                .evaluate_javascript("__nui.tick()", move |result| {
                    if let Ok(JSValue::String(names)) = result {
                        delegate
                            .hung
                            .borrow_mut()
                            .extend(names.lines().map(str::to_owned));
                    }
                });
        }
    }
}

/// The player's overlay plays no sound and no video: the engine gets a backend that plays nothing, before
/// it makes its own. That one looks through every GStreamer plugin the first time a copy of the program
/// runs, which took 4 to 17 seconds on a PC whose processor was busy.
pub(super) fn without_media() {
    servo_media::ServoMedia::init::<servo_media_dummy::DummyBackend>();
    // It is made on a thread of its own: the first one made stays.
    let _ = servo_media::ServoMedia::get();
}

/// Sound and video (feature `media`): GStreamer's plugins come from `plugins\` beside this
/// program and from nowhere else (not a GStreamer installed on the PC, not `GST_PLUGIN_PATH`).
/// Servo first looks for its own list of plugins beside the program, does not find them all
/// (gst-libav, among others, is not shipped), and then takes what this path holds.
#[cfg(feature = "media")]
pub(super) fn prepare_media() {
    let Some(folder) = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(std::path::Path::to_path_buf))
    else {
        return;
    };
    // GStreamer's list of what the plugins hold, kept between runs; one for each copy of the
    // program, so two installations never share it.
    let key = folder
        .to_string_lossy()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    let registry = std::env::temp_dir().join(format!("romevi-nui-gstreamer-{key:016x}.bin"));
    // SAFETY: the first thing `main` does, before any thread of this program starts.
    unsafe {
        for name in ["GST_PLUGIN_SYSTEM_PATH_1_0", "GST_PLUGIN_SYSTEM_PATH"] {
            std::env::set_var(name, folder.join("plugins"));
        }
        for name in [
            "GST_PLUGIN_PATH_1_0",
            "GST_PLUGIN_PATH",
            "GST_PLUGIN_SCANNER_1_0",
            "GST_PLUGIN_SCANNER",
        ] {
            std::env::remove_var(name);
        }
        // Plugins are looked at in this process: no helper program to start or sandbox.
        std::env::set_var("GST_REGISTRY_FORK", "no");
        std::env::set_var("GST_REGISTRY_1_0", registry);
    }
    // H.264 video, by Windows' own decoder, if this Windows has one; registered before the
    // engine asks what it can play.
    romevi_nui::h264::register();
    // Motion JPEG video (a screen recording made without an H.264 encoder), by our own decoder,
    // on every PC; it says so in framework.log.
    romevi_nui::jpeg::register();
    // Ogg sound at the right speed (see romevi_nui::ogg).
    romevi_nui::ogg::register();
    // Their sound's way into a recording of the game (see romevi_nui::sound_tap).
    romevi_nui::sound_tap::register();
}

/// What to do with `request` of the pages `pages` hold.
fn route_of(request: &WebResourceRequest, pages: &Pages) -> Route {
    let header = |name: &str| {
        let value = request.headers.get(name)?;
        value.to_str().ok().map(str::to_owned)
    };
    let route = pages.route(
        request.method.as_str(),
        request.url.as_str(),
        request.is_for_main_frame,
        header,
    );
    let referrer = request.referrer_url.as_ref().map(|from| from.as_str());
    match route {
        Route::Web if request.is_redirect && !pages.may_be_sent_on(referrer) => Route::Blocked,
        // Without the connection guard nothing would keep a site off this PC's network.
        Route::Web if !guard::live() => Route::Blocked,
        route => route,
    }
}

/// The engine's preferences: what a page has no use for over a game is off.
pub(super) fn preferences() -> Preferences {
    Preferences {
        // Nothing behind the pages: the game shows through.
        shell_background_color_rgba: [0.0, 0.0, 0.0, 0.0],
        // What a page has no use for over a game, and should not reach.
        dom_webrtc_enabled: false,
        dom_bluetooth_enabled: false,
        dom_geolocation_enabled: false,
        dom_notification_enabled: false,
        dom_serviceworker_enabled: false,
        dom_sharedworker_enabled: false,
        dom_webxr_enabled: false,
        dom_webgpu_enabled: false,
        dom_gamepad_enabled: false,
        dom_async_clipboard_enabled: false,
        dom_allow_scripts_to_close_windows: false,
        devtools_server_enabled: false,
        network_local_directory_listing_enabled: false,
        network_http_disk_cache: String::new(),
        // Each page runs on a script thread of its own (each is its own site): this much
        // JavaScript memory each, in MiB.
        js_mem_max: 256,
        ..Preferences::default()
    }
}
