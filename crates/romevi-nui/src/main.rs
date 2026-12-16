// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `romevi-nui.exe`: the browser engine (Servo) beside the game.
//!
//! Started by the game, locked down ([`romevi_nui::launch`]), with the handles of its two pipes
//! and of the picture's memory:
//!
//! ```text
//! romevi-nui --control-in <handle> --control-out <handle> --frame <handle> --width 1920 --height 1080
//! ```
//!
//! It ends when the game closes the pipes.
//!
//! One thread (`main`) does everything the player sees: the engine's turns, the game's words
//! and input, the pictures. Another (`romevi-nui-alive`) tells the game once a second how long
//! ago that loop last finished a turn and which step it is in ([`FromHost::Alive`]), so a host
//! that gets no processor time is told from one whose loop is stuck. A panic in any thread is
//! written to the game's log before the program ends.
use romevi_nui::{
    audio,
    ipc::{self, FromHost, ToHost},
    shm::{self, Shared},
    web::{self, Answer, Pages, Route},
};
use romevi_session::resource::ui::UiIndex;
use servo::{
    ClipboardDelegate, Code, ConsoleLogLevel, DeviceIntRect, DevicePoint, EventLoopWaker,
    InputEvent, JSValue, Key, KeyState, KeyboardEvent, LoadStatus, Location, Modifiers,
    MouseButton, MouseButtonAction, MouseButtonEvent, MouseMoveEvent, NamedKey, NavigationRequest,
    PermissionRequest, Preferences, RenderingContext, ServoBuilder, SoftwareRenderingContext,
    StringRequest, WebResourceLoad, WebResourceResponse, WebView, WebViewBuilder, WebViewDelegate,
    WheelDelta, WheelEvent, WheelMode,
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs::File,
    io::{BufReader, Write},
    os::windows::io::{FromRawHandle, RawHandle},
    rc::Rc,
    sync::{
        Mutex, OnceLock, PoisonError, TryLockError,
        atomic::{AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// How long a page waits for the server's answer to a callback.
const CALLBACK_TIMEOUT: Duration = Duration::from_secs(30);

/// The pipe to the game: the main loop's words, the heartbeat's and a panic's, a line each.
static OUTPUT: OnceLock<Mutex<File>> = OnceLock::new();
/// When this program started: what [`TURNED`] counts from.
static BORN: OnceLock<Instant> = OnceLock::new();
/// When the main loop last finished a turn, in milliseconds since [`BORN`]; 0: not yet.
static TURNED: AtomicU64 = AtomicU64::new(0);
/// The step of a turn the main loop is in ([`Phase`]).
static PHASE: AtomicUsize = AtomicUsize::new(Phase::Start as usize);

/// The steps of a turn of the main loop, in the order of `ipc::PHASES`, which names them.
#[derive(Clone, Copy)]
enum Phase {
    Start,
    Spin,
    Serve,
    Messages,
    Write,
    Paint,
    Read,
    Rest,
}

/// The main loop is at `phase`.
fn phase(phase: Phase) {
    PHASE.store(phase as usize, Ordering::Relaxed);
}

fn since_born() -> u64 {
    BORN.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Write `message` to the game; an error when it is gone.
fn say(message: &FromHost) -> std::io::Result<()> {
    let output = OUTPUT
        .get()
        .ok_or_else(|| std::io::Error::other("no pipe to the game"))?;
    let mut output = output.lock().unwrap_or_else(PoisonError::into_inner);
    ipc::write(&mut *output, message)
}

/// What the heartbeat says now: how long ago the main loop finished a turn, and where it is.
/// Until its first turn is done, the program's age and `start`.
fn heartbeat_word() -> FromHost {
    let now = since_born();
    let turned = TURNED.load(Ordering::Acquire);
    let phase = if turned == 0 {
        ipc::PHASES[Phase::Start as usize]
    } else {
        ipc::PHASES
            .get(PHASE.load(Ordering::Relaxed))
            .copied()
            .unwrap_or("rest")
    };
    FromHost::Alive {
        turned_ms: now.saturating_sub(turned),
        phase: phase.to_owned(),
    }
}

/// Once a second, on a thread of its own: [`heartbeat_word`] to the game. It stops when the
/// game is gone.
fn heartbeat() {
    let spawned = std::thread::Builder::new()
        .name("romevi-nui-alive".into())
        .spawn(|| {
            loop {
                std::thread::sleep(Duration::from_secs(1));
                if say(&heartbeat_word()).is_err() {
                    return;
                }
            }
        });
    if let Err(error) = spawned {
        eprintln!("romevi-nui: no heartbeat: {error}");
    }
}

/// A panic in any thread (the engine's included) is written to the game's log, one line with
/// the thread, the place and the message, before the program goes on as it would (Rust's own
/// report goes to a standard error nobody reads).
fn report_panics() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let place = info
            .location()
            .map_or_else(String::new, |at| format!(" at {}:{}", at.file(), at.line()));
        let payload = info.payload();
        let mut message = payload
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".to_owned());
        if message.len() > 2000 {
            let mut end = 2000;
            while !message.is_char_boundary(end) {
                end -= 1;
            }
            message.truncate(end);
            message.push_str("...");
        }
        let text = format!(
            "the host panicked in thread {}{place}: {message}",
            thread.name().unwrap_or("(unnamed)")
        );
        if let Some(output) = OUTPUT.get() {
            // Not `lock`: the thread that panicked may be the one holding it.
            for _ in 0..50 {
                match output.try_lock() {
                    Ok(mut output) => {
                        let _ = ipc::write(&mut *output, &FromHost::Log { text });
                        break;
                    }
                    Err(TryLockError::Poisoned(poisoned)) => {
                        let _ = ipc::write(&mut *poisoned.into_inner(), &FromHost::Log { text });
                        break;
                    }
                    Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(2)),
                }
            }
        }
        previous(info);
    }));
}

#[derive(Clone)]
struct Waker;
impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }
    fn wake(&self) {}
}

#[derive(Default)]
struct Delegate {
    /// The frame holder finished loading: frames can be added.
    ready: Cell<bool>,
    /// The engine has a new picture.
    dirty: Cell<bool>,
    log: RefCell<VecDeque<String>>,
    /// What the pages ask to load, for the host to answer ([`Host::serve`]).
    loads: RefCell<VecDeque<WebResourceLoad>>,
    /// The pages shown: where frames may go.
    pages: Rc<RefCell<Pages>>,
    /// Pages that stopped answering, by resource.
    hung: RefCell<Vec<String>>,
}

/// The pages' clipboard: theirs alone. They copy and paste among themselves; the player's own
/// clipboard is never read or written.
#[derive(Default)]
struct Clipboard(RefCell<String>);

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

impl Delegate {
    fn note(&self, text: String) {
        let mut log = self.log.borrow_mut();
        if log.len() < 64 {
            log.push_back(text);
        }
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
        if matches!(level, ConsoleLogLevel::Warn | ConsoleLogLevel::Error) {
            self.note(format!("page {level:?}: {message}"));
        }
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

struct Arguments {
    input: usize,
    output: usize,
    frame: usize,
    width: u32,
    height: u32,
}

fn arguments() -> Option<Arguments> {
    let mut values = BTreeMap::new();
    let mut args = std::env::args().skip(1);
    while let Some(name) = args.next() {
        values.insert(name, args.next()?);
    }
    let mut number = |name: &str| values.remove(name)?.parse().ok();
    Some(Arguments {
        input: number("--control-in")?,
        output: number("--control-out")?,
        frame: number("--frame")?,
        width: u32::try_from(number("--width")?).ok()?,
        height: u32::try_from(number("--height")?).ok()?,
    })
}

fn clamp(width: u32, height: u32) -> (u32, u32) {
    (
        width.clamp(320, shm::MAX_WIDTH),
        height.clamp(200, shm::MAX_HEIGHT),
    )
}

/// What the game's key is to a page: its name and where it is on the keyboard.
fn key(virtual_key: u32, text: Option<&str>) -> (Key, Code) {
    let named = |key: NamedKey, code: Code| (Key::Named(key), code);
    match virtual_key {
        0x08 => named(NamedKey::Backspace, Code::Backspace),
        0x09 => named(NamedKey::Tab, Code::Tab),
        0x0d => named(NamedKey::Enter, Code::Enter),
        0x10 | 0xa0 => named(NamedKey::Shift, Code::ShiftLeft),
        0xa1 => named(NamedKey::Shift, Code::ShiftRight),
        0x11 | 0xa2 => named(NamedKey::Control, Code::ControlLeft),
        0xa3 => named(NamedKey::Control, Code::ControlRight),
        0x12 | 0xa4 => named(NamedKey::Alt, Code::AltLeft),
        0xa5 => named(NamedKey::Alt, Code::AltRight),
        0x1b => named(NamedKey::Escape, Code::Escape),
        0x21 => named(NamedKey::PageUp, Code::PageUp),
        0x22 => named(NamedKey::PageDown, Code::PageDown),
        0x23 => named(NamedKey::End, Code::End),
        0x24 => named(NamedKey::Home, Code::Home),
        0x25 => named(NamedKey::ArrowLeft, Code::ArrowLeft),
        0x26 => named(NamedKey::ArrowUp, Code::ArrowUp),
        0x27 => named(NamedKey::ArrowRight, Code::ArrowRight),
        0x28 => named(NamedKey::ArrowDown, Code::ArrowDown),
        0x2d => named(NamedKey::Insert, Code::Insert),
        0x2e => named(NamedKey::Delete, Code::Delete),
        0x70..=0x7b => {
            const KEYS: [(NamedKey, Code); 12] = [
                (NamedKey::F1, Code::F1),
                (NamedKey::F2, Code::F2),
                (NamedKey::F3, Code::F3),
                (NamedKey::F4, Code::F4),
                (NamedKey::F5, Code::F5),
                (NamedKey::F6, Code::F6),
                (NamedKey::F7, Code::F7),
                (NamedKey::F8, Code::F8),
                (NamedKey::F9, Code::F9),
                (NamedKey::F10, Code::F10),
                (NamedKey::F11, Code::F11),
                (NamedKey::F12, Code::F12),
            ];
            let (key, code) = KEYS[(virtual_key - 0x70) as usize];
            named(key, code)
        }
        _ => {
            let code = match virtual_key {
                0x20 => Code::Space,
                0x30..=0x39 => [
                    Code::Digit0,
                    Code::Digit1,
                    Code::Digit2,
                    Code::Digit3,
                    Code::Digit4,
                    Code::Digit5,
                    Code::Digit6,
                    Code::Digit7,
                    Code::Digit8,
                    Code::Digit9,
                ][(virtual_key - 0x30) as usize],
                0x41..=0x5a => [
                    Code::KeyA,
                    Code::KeyB,
                    Code::KeyC,
                    Code::KeyD,
                    Code::KeyE,
                    Code::KeyF,
                    Code::KeyG,
                    Code::KeyH,
                    Code::KeyI,
                    Code::KeyJ,
                    Code::KeyK,
                    Code::KeyL,
                    Code::KeyM,
                    Code::KeyN,
                    Code::KeyO,
                    Code::KeyP,
                    Code::KeyQ,
                    Code::KeyR,
                    Code::KeyS,
                    Code::KeyT,
                    Code::KeyU,
                    Code::KeyV,
                    Code::KeyW,
                    Code::KeyX,
                    Code::KeyY,
                    Code::KeyZ,
                ][(virtual_key - 0x41) as usize],
                _ => Code::Unidentified,
            };
            let key = match text {
                Some(text) if !text.is_empty() => Key::Character(text.into()),
                _ if virtual_key == 0x20 => Key::Character(" ".into()),
                _ => Key::Named(NamedKey::Unidentified),
            };
            (key, code)
        }
    }
}

struct Host {
    webview: WebView,
    context: Rc<dyn RenderingContext>,
    delegate: Rc<Delegate>,
    pages: Rc<RefCell<Pages>>,
    picture: Shared,
    /// The version of each resource's page shown.
    versions: BTreeMap<String, String>,
    /// What to tell the game.
    outbox: Vec<FromHost>,
    /// Files asked of the game, and the loads waiting for them.
    files: BTreeMap<u64, (WebResourceLoad, String, String)>,
    /// Callbacks sent to the server, and the loads waiting for its answer.
    calls: BTreeMap<u64, (WebResourceLoad, Instant)>,
    next: u64,
    /// Sites already said to be refused (once each in the log).
    refused: BTreeSet<String>,
    /// What to tell the frame holder once it has loaded.
    scripts: VecDeque<String>,
    pointer: DevicePoint,
    modifiers: Modifiers,
    pixels: Vec<u8>,
    /// How the picture is read ([`Host::read_direct`]); `None` until the engine's graphics
    /// were asked what they can do.
    direct: Option<Read>,
    /// The pages' sound level, for the thread that sets it ([`sound`]).
    sound: mpsc::Sender<audio::Level>,
    /// How long making the pictures took (`ROMEVI_NUI_STATS=1`: said every 5 seconds).
    stats: Option<Stats>,
}

/// Where the time of the pictures went since the last word on it.
#[derive(Default)]
struct Stats {
    since: Option<Instant>,
    pictures: u32,
    paint: Duration,
    read: Duration,
    convert: Duration,
    write: Duration,
}

impl Stats {
    fn note(&mut self) -> Option<String> {
        let since = *self.since.get_or_insert_with(Instant::now);
        if since.elapsed() < Duration::from_secs(5) {
            return None;
        }
        let taken = std::mem::take(self);
        self.since = Some(Instant::now());
        let each =
            |total: Duration| total.as_secs_f64() * 1000.0 / f64::from(taken.pictures.max(1));
        Some(format!(
            "pictures: {:.1} a second; each: painting {:.1} ms, reading back {:.1} ms, \
             converting {:.1} ms, handing over {:.1} ms",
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
fn sound() -> mpsc::Sender<audio::Level> {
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
    fn run(&mut self, script: String) {
        self.scripts.push_back(script);
        self.flush();
    }

    fn flush(&mut self) {
        if !self.delegate.ready.get() {
            return;
        }
        while let Some(script) = self.scripts.pop_front() {
            let delegate = Rc::clone(&self.delegate);
            self.webview.evaluate_javascript(script, move |result| {
                if let Err(error) = result {
                    delegate.note(format!("the frame holder refused a call: {error:?}"));
                }
            });
        }
    }

    /// Answer a load with `answer`.
    fn respond(load: WebResourceLoad, answer: Answer) {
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
    fn block(load: WebResourceLoad) {
        let url = load.request().url.clone().into_url();
        load.intercept(WebResourceResponse::new(url)).cancel();
    }

    /// Every load the pages asked for since the last turn.
    fn serve(&mut self) {
        let loads: Vec<WebResourceLoad> = self.delegate.loads.borrow_mut().drain(..).collect();
        for load in loads {
            let request = load.request();
            let url = request.url.as_str().to_owned();
            let headers = request.headers.clone();
            let header = |name: &str| {
                headers
                    .get(name)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_owned)
            };
            let route = self.pages.borrow().route(
                request.method.as_str(),
                &url,
                request.is_for_main_frame,
                header,
            );
            match route {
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
                    self.files.insert(self.next, (load, resource, path));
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
                    });
                    self.calls.insert(self.next, (load, Instant::now()));
                }
            }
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

    /// The file the game read for a page (`None`: there is none).
    fn file(&mut self, id: u64, bytes: Option<Vec<u8>>) {
        if let Some((load, resource, path)) = self.files.remove(&id) {
            let answer = self.pages.borrow().file(&resource, &path, bytes);
            Self::respond(load, answer);
        }
    }

    /// Once a second: ask which pages stopped answering. (That the host runs, the heartbeat
    /// says: [`heartbeat`].)
    fn tick(&mut self) {
        for resource in self.delegate.hung.borrow_mut().drain(..) {
            if self.versions.contains_key(&resource) {
                self.outbox.push(FromHost::Hung { resource });
            }
        }
        if self.delegate.ready.get() {
            let delegate = Rc::clone(&self.delegate);
            self.webview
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

    fn handle(&mut self, message: ToHost) -> bool {
        let quote = |value: &str| serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into());
        match message {
            ToHost::Page {
                resource,
                version,
                server,
                index,
            } => {
                if self.versions.get(&resource) == Some(&version) {
                    return true;
                }
                let index = serde_json::to_vec(&index)
                    .ok()
                    .and_then(|bytes| UiIndex::parse(&bytes).ok());
                let Some(index) = index else {
                    self.delegate
                        .note(format!("{resource}: its page's file list is not valid"));
                    return true;
                };
                let added = self
                    .pages
                    .borrow_mut()
                    .add(&resource, &server, &index.sites);
                match added {
                    Some((base, _)) => {
                        let url = format!("{base}{}", web::encode_path(&index.page));
                        self.versions.insert(resource.clone(), version);
                        self.run(format!("__nui.add({}, {})", quote(&resource), quote(&url)));
                    }
                    None => self.delegate.note(format!(
                        "{resource}: its page cannot be shown under that name"
                    )),
                }
            }
            // Its bytes came with it ([`Host::file`]).
            ToHost::File { .. } => {}
            ToHost::Unload { resource } => {
                if self.versions.remove(&resource).is_some() {
                    self.pages.borrow_mut().remove(&resource);
                    self.run(format!("__nui.remove({})", quote(&resource)));
                }
            }
            ToHost::Message { resource, data } => {
                self.run(format!("__nui.message({}, {data})", quote(&resource)));
            }
            ToHost::Focus {
                resource,
                focus,
                cursor,
            } => {
                self.run(format!(
                    "__nui.focus({}, {focus}, {cursor})",
                    quote(&resource)
                ));
            }
            ToHost::Reply { id, status, body } => {
                if let Some((load, _)) = self.calls.remove(&id) {
                    Self::respond(load, Answer::json(status, &body));
                }
            }
            ToHost::Audio { volume, muted } => {
                let _ = self.sound.send(audio::Level { volume, muted });
            }
            ToHost::Resize { width, height } => {
                let (width, height) = clamp(width, height);
                let size = dpi::PhysicalSize::new(width, height);
                if self.context.size() != size {
                    self.webview.resize(size);
                    self.delegate.dirty.set(true);
                }
            }
            ToHost::MouseMove { x, y } => {
                self.pointer = DevicePoint::new(x, y);
                self.webview
                    .notify_input_event(InputEvent::MouseMove(MouseMoveEvent::new(
                        self.pointer.into(),
                    )));
            }
            ToHost::MouseButton { button, down } => {
                let button = match button {
                    0 => MouseButton::Primary,
                    1 => MouseButton::Auxiliary,
                    _ => MouseButton::Secondary,
                };
                let action = if down {
                    MouseButtonAction::Down
                } else {
                    MouseButtonAction::Up
                };
                self.webview
                    .notify_input_event(InputEvent::MouseButton(MouseButtonEvent::new(
                        action,
                        button,
                        self.pointer.into(),
                    )));
            }
            ToHost::Wheel { delta } => {
                let delta = WheelDelta {
                    x: 0.0,
                    y: f64::from(delta),
                    z: 0.0,
                    mode: WheelMode::DeltaPixel,
                };
                self.webview
                    .notify_input_event(InputEvent::Wheel(WheelEvent::new(
                        delta,
                        self.pointer.into(),
                        self.modifiers,
                    )));
            }
            ToHost::Key {
                key: virtual_key,
                down,
                text,
            } => {
                let modifier = match virtual_key {
                    0x10 | 0xa0 | 0xa1 => Modifiers::SHIFT,
                    0x11 | 0xa2 | 0xa3 => Modifiers::CONTROL,
                    0x12 | 0xa4 | 0xa5 => Modifiers::ALT,
                    _ => Modifiers::empty(),
                };
                self.modifiers.set(modifier, down);
                let (key, code) = key(virtual_key, text.as_deref());
                let state = if down { KeyState::Down } else { KeyState::Up };
                self.webview.notify_input_event(InputEvent::Keyboard(
                    KeyboardEvent::new_without_event(
                        state,
                        key,
                        code,
                        Location::Standard,
                        self.modifiers,
                        false,
                        false,
                    ),
                ));
            }
            ToHost::Quit => return false,
        }
        true
    }

    /// Hand the engine's new picture to the game.
    fn publish(&mut self) {
        if !self.delegate.dirty.replace(false) {
            return;
        }
        let started = Instant::now();
        phase(Phase::Paint);
        self.webview.paint();
        let painted = Instant::now();
        phase(Phase::Read);
        if let Some((drawn, written)) = self.read_direct() {
            if let Some(stats) = &mut self.stats {
                stats.pictures += 1;
                stats.paint += painted - started;
                stats.read += drawn - painted;
                stats.write += written - drawn;
            }
            return;
        }
        let size = self.context.size2d().to_i32();
        let Some(image) = self.context.read_to_image(DeviceIntRect::from_size(size)) else {
            return;
        };
        let read = Instant::now();
        let (width, height) = (image.width(), image.height());
        // The engine's picture is RGBA, premultiplied; the game wants BGRA.
        self.pixels.clear();
        self.pixels.extend_from_slice(image.as_raw());
        let mut visible = false;
        for pixel in self.pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            visible |= pixel[3] != 0;
        }
        let converted = Instant::now();
        self.picture.write(width, height, visible, &self.pixels);
        if let Some(stats) = &mut self.stats {
            stats.pictures += 1;
            stats.paint += painted - started;
            stats.read += read - painted;
            stats.convert += converted - read;
            stats.write += converted.elapsed();
        }
    }

    /// Read the picture as the game wants it (BGRA, top row first) with as few copies as the
    /// engine's graphics allow, where the engine's own way makes three (its picture, upside
    /// down and RGBA, turned over, then made BGRA here and copied). Desktop OpenGL reads BGRA
    /// and the rows are turned over as they are handed over; ANGLE (OpenGL ES) reads BGRA with
    /// one extension, and straight into the shared memory, top row first, with another. `None`
    /// when it cannot (then the engine's way does), and otherwise when the engine finished
    /// drawing and when the picture was handed over.
    fn read_direct(&mut self) -> Option<(Instant, Instant)> {
        use gleam::gl;
        /// `GL_ANGLE_pack_reverse_row_order`: rows read top to bottom.
        const PACK_REVERSE_ROW_ORDER_ANGLE: gl::GLenum = 0x93A4;
        let gl = self.context.gleam_gl_api();
        let way = match self.direct {
            Some(way) => way,
            None => {
                let way = Read::of(&*gl);
                if way == Read::Engine {
                    self.delegate.note(format!(
                        "pictures are read the engine's way (slower): its graphics ({}) cannot \
                         hand them over as BGRA",
                        gl.get_string(gl::VERSION)
                    ));
                }
                self.direct = Some(way);
                way
            }
        };
        if way == Read::Engine {
            return None;
        }
        let size = self.context.size2d();
        let (width, height) = (size.width as usize, size.height as usize);
        // What the engine's own drawing left in the error flag is not ours.
        for _ in 0..8 {
            if gl.get_error() == gl::NO_ERROR {
                break;
            }
        }
        self.context.prepare_for_rendering();
        // As the engine does before reading (a driver's bug it works around).
        gl.bind_vertex_array(0);
        gl.pixel_store_i(gl::PACK_ROW_LENGTH, 0);
        let read = |into: &mut [u8]| {
            gl.read_pixels_into_buffer(
                0,
                0,
                width as i32,
                height as i32,
                gl::BGRA,
                gl::UNSIGNED_BYTE,
                into,
            );
            gl.get_error() == gl::NO_ERROR
        };
        let (drawn, written) = if way == Read::Straight {
            // The drawing done first, so the shared picture is only being written while it is
            // copied.
            gl.finish();
            let drawn = Instant::now();
            gl.pixel_store_i(PACK_REVERSE_ROW_ORDER_ANGLE, 1);
            let written = self
                .picture
                .write_with(width as u32, height as u32, |pixels| {
                    read(pixels).then(|| shows(pixels))
                });
            gl.pixel_store_i(PACK_REVERSE_ROW_ORDER_ANGLE, 0);
            (drawn, written)
        } else {
            self.pixels.resize(width * height * 4, 0);
            let done = read(&mut self.pixels);
            let drawn = Instant::now();
            let visible = done && shows(&self.pixels);
            let row = width * 4;
            let pixels = &self.pixels;
            let written = self
                .picture
                .write_with(width as u32, height as u32, |into| {
                    done.then(|| {
                        // OpenGL's rows go bottom to top.
                        for (to, from) in into
                            .chunks_exact_mut(row)
                            .zip(pixels.chunks_exact(row).rev())
                        {
                            to.copy_from_slice(from);
                        }
                        visible
                    })
                });
            (drawn, written)
        };
        if !written {
            self.direct = Some(Read::Engine);
            self.delegate.note(
                "reading a picture as the game wants it failed: they are read the engine's way \
                 (slower) from now on"
                    .into(),
            );
            return None;
        }
        Some((drawn, Instant::now()))
    }
}

/// How the host reads the engine's pictures ([`Host::read_direct`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Read {
    /// As BGRA, top row first, straight into the shared memory (ANGLE).
    Straight,
    /// As BGRA, the rows turned over as they are handed over (desktop OpenGL).
    Turned,
    /// The engine's own way.
    Engine,
}

impl Read {
    /// What the engine's graphics `gl` (current) can do.
    fn of(gl: &dyn gleam::gl::Gl) -> Read {
        use gleam::gl;
        let version = gl.get_string(gl::VERSION);
        // OpenGL ES 3 and desktop OpenGL 3 name their extensions one by one; older ones in
        // one string.
        let mut count = [0];
        // SAFETY: one integer, into an array of one.
        unsafe { gl.get_integer_v(gl::NUM_EXTENSIONS, &mut count) };
        let mut names: Vec<String> = (0..count[0].max(0) as u32)
            .map(|index| gl.get_string_i(gl::EXTENSIONS, index))
            .collect();
        if names.is_empty() {
            names = gl
                .get_string(gl::EXTENSIONS)
                .split_whitespace()
                .map(str::to_owned)
                .collect();
        }
        for _ in 0..8 {
            if gl.get_error() == gl::NO_ERROR {
                break;
            }
        }
        let has = |name: &str| names.iter().any(|n| n == name);
        if !version.starts_with("OpenGL ES") {
            // BGRA is desktop OpenGL's own (1.2 on).
            Read::Turned
        } else if !has("GL_EXT_read_format_bgra") {
            Read::Engine
        } else if has("GL_ANGLE_pack_reverse_row_order") {
            Read::Straight
        } else {
            Read::Turned
        }
    }
}

/// Whether anything in `bgra` (premultiplied BGRA) shows: a pixel not fully transparent. Stops
/// at the first.
fn shows(bgra: &[u8]) -> bool {
    let (words, rest) = bgra.as_chunks::<8>();
    // The alpha of two pixels in each eight bytes.
    words
        .iter()
        .any(|word| u64::from_le_bytes(*word) & 0xff00_0000_ff00_0000 != 0)
        || rest.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0)
}

/// Sound and video (feature `media`): GStreamer's plugins come from `plugins\` beside this
/// program and from nowhere else (not a GStreamer installed on the PC, not `GST_PLUGIN_PATH`).
/// Servo first looks for its own list of plugins beside the program, does not find them all
/// (gst-libav, among others, is not shipped), and then takes what this path holds.
#[cfg(feature = "media")]
fn prepare_media() {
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
    // Ogg sound at the right speed (see romevi_nui::ogg).
    romevi_nui::ogg::register();
}

/// The game's words as the reading thread hands them over (a file's bytes with its line);
/// `None` when the game is gone.
type Words = Option<(ToHost, Option<Vec<u8>>)>;

/// The game's words that came since the last look, handed to the host. `false` when the game
/// said to quit or is gone.
fn take(host: &mut Host, messages: &mpsc::Receiver<Words>) -> bool {
    loop {
        match messages.try_recv() {
            Ok(Some((ToHost::File { id, size }, bytes))) => {
                host.file(id, if size.is_some() { bytes } else { None });
            }
            Ok(Some((message, _))) => {
                if !host.handle(message) {
                    return false;
                }
            }
            Ok(None) | Err(mpsc::TryRecvError::Disconnected) => return false,
            Err(mpsc::TryRecvError::Empty) => return true,
        }
    }
}

fn main() {
    BORN.get_or_init(Instant::now);
    #[cfg(feature = "media")]
    prepare_media();
    let Some(arguments) = arguments() else {
        eprintln!(
            "romevi-nui is started by the game: --control-in <handle> --control-out <handle> --frame <handle> --width <w> --height <h>"
        );
        std::process::exit(2);
    };
    let fail = |what: &str, error: &dyn std::fmt::Display| -> ! {
        eprintln!("romevi-nui: {what}: {error}");
        std::process::exit(1);
    };
    let picture =
        Shared::from_handle(arguments.frame).unwrap_or_else(|e| fail("the picture's memory", &e));
    // SAFETY: the game handed this process these two pipe ends, for it alone.
    let (input, output) = unsafe {
        (
            File::from_raw_handle(arguments.input as RawHandle),
            File::from_raw_handle(arguments.output as RawHandle),
        )
    };
    let _ = OUTPUT.set(Mutex::new(output));
    report_panics();
    heartbeat();

    // The game's messages, read on a thread of their own (a file's bytes with its line);
    // `None` when it is gone.
    let (to_host, messages) = mpsc::channel::<Words>();
    std::thread::spawn(move || {
        let mut input = BufReader::new(input);
        loop {
            let message = match ipc::read::<ToHost>(&mut input) {
                Ok(Some(ToHost::File {
                    id,
                    size: Some(size),
                })) => match ipc::read_bytes(&mut input, size) {
                    Ok(bytes) => Some((
                        ToHost::File {
                            id,
                            size: Some(size),
                        },
                        Some(bytes),
                    )),
                    Err(_) => None,
                },
                Ok(Some(message)) => Some((message, None)),
                _ => None,
            };
            let end = message.is_none();
            if to_host.send(message).is_err() || end {
                return;
            }
        }
    });

    let (width, height) = clamp(arguments.width, arguments.height);
    let context: Rc<dyn RenderingContext> = Rc::new(
        SoftwareRenderingContext::new(dpi::PhysicalSize::new(width, height))
            .unwrap_or_else(|e| fail("making a picture to draw into", &format!("{e:?}"))),
    );
    if let Err(error) = context.make_current() {
        fail("making a picture to draw into", &format!("{error:?}"));
    }
    let preferences = Preferences {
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
    };
    let servo = ServoBuilder::default()
        .preferences(preferences)
        .event_loop_waker(Box::new(Waker))
        .build();
    let pages = Rc::new(RefCell::new(Pages::default()));
    let delegate = Rc::new(Delegate {
        pages: Rc::clone(&pages),
        ..Delegate::default()
    });
    let webview = WebViewBuilder::new(&servo, context.clone())
        .delegate(delegate.clone())
        .clipboard_delegate(Rc::new(Clipboard::default()))
        .url(
            web::ROOT_URL
                .parse()
                .unwrap_or_else(|e| fail("the frame holder's address", &e)),
        )
        .build();
    webview.show();
    webview.set_focused(true);
    let mut host = Host {
        webview,
        context,
        delegate,
        pages,
        picture,
        versions: BTreeMap::new(),
        outbox: Vec::new(),
        files: BTreeMap::new(),
        calls: BTreeMap::new(),
        next: 0,
        refused: BTreeSet::new(),
        scripts: VecDeque::new(),
        pointer: DevicePoint::new(0.0, 0.0),
        modifiers: Modifiers::empty(),
        pixels: Vec::new(),
        direct: None,
        sound: sound(),
        stats: (std::env::var("ROMEVI_NUI_STATS").as_deref() == Ok("1")).then(Stats::default),
    };
    let mut ticked = Instant::now();
    'run: loop {
        phase(Phase::Spin);
        servo.spin_event_loop();
        phase(Phase::Serve);
        host.serve();
        host.flush();
        phase(Phase::Messages);
        if !take(&mut host, &messages) {
            break 'run;
        }
        phase(Phase::Write);
        if ticked.elapsed() >= Duration::from_secs(1) {
            ticked = Instant::now();
            host.tick();
        }
        if let Some(note) = host.stats.as_mut().and_then(Stats::note) {
            host.delegate.note(note);
        }
        let notes: Vec<String> = host.delegate.log.borrow_mut().drain(..).collect();
        host.outbox
            .extend(notes.into_iter().map(|text| FromHost::Log { text }));
        #[cfg(feature = "media")]
        host.outbox.extend(
            romevi_nui::h264::notes()
                .into_iter()
                .map(|text| FromHost::Log { text }),
        );
        let outbox = std::mem::take(&mut host.outbox);
        if !outbox.is_empty() {
            let Some(output) = OUTPUT.get() else {
                break 'run;
            };
            let mut output = output.lock().unwrap_or_else(PoisonError::into_inner);
            for message in outbox {
                if ipc::write(&mut *output, &message).is_err() {
                    break 'run;
                }
            }
            let _ = output.flush();
        }
        host.publish();
        // A click or key that came while the picture was made reaches the page in this turn,
        // not after the pause and another picture.
        phase(Phase::Messages);
        if !take(&mut host, &messages) {
            break 'run;
        }
        phase(Phase::Spin);
        servo.spin_event_loop();
        TURNED.store(since_born().max(1), Ordering::Release);
        phase(Phase::Rest);
        std::thread::sleep(Duration::from_millis(2));
    }
    // The engine's threads do not all end by themselves; the game is gone, so is this.
    std::process::exit(0);
}
