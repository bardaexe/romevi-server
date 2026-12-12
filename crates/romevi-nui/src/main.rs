//! `romevi-nui.exe`: the browser engine (Servo) beside the game.
//!
//! Started by the game with where to reach it and the name of the picture's memory:
//!
//! ```text
//! romevi-nui --control 127.0.0.1:<port> --token <secret> --frame <memory name> --width 1920 --height 1080
//! ```
//!
//! It ends when the game closes the connection.
use romevi_nui::{
    audio,
    ipc::{self, FromHost, ToHost},
    shm::{self, Shared},
    web::{Callback, Site, Web},
};
use romevi_session::resource::{ui::UiIndex, ui_cache::Page};
use servo::{
    Code, ConsoleLogLevel, DeviceIntRect, DevicePoint, EventLoopWaker, InputEvent, Key, KeyState,
    KeyboardEvent, LoadStatus, Location, Modifiers, MouseButton, MouseButtonAction,
    MouseButtonEvent, MouseMoveEvent, NamedKey, Preferences, RenderingContext, ServoBuilder,
    SoftwareRenderingContext, WebView, WebViewBuilder, WebViewDelegate, WheelDelta, WheelEvent,
    WheelMode,
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, VecDeque},
    io::BufReader,
    net::TcpStream,
    rc::Rc,
    sync::mpsc,
    time::Duration,
};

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
}

struct Arguments {
    control: String,
    token: String,
    frame: String,
    width: u32,
    height: u32,
}

fn arguments() -> Option<Arguments> {
    let mut values = BTreeMap::new();
    let mut args = std::env::args().skip(1);
    while let Some(name) = args.next() {
        values.insert(name, args.next()?);
    }
    Some(Arguments {
        control: values.remove("--control")?,
        token: values.remove("--token")?,
        frame: values.remove("--frame")?,
        width: values.remove("--width")?.parse().ok()?,
        height: values.remove("--height")?.parse().ok()?,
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
    web: std::sync::Arc<Web>,
    picture: Shared,
    /// Each resource's site, and the version of the page it serves.
    sites: BTreeMap<String, (Site, String)>,
    /// What to tell the frame holder once it has loaded.
    scripts: VecDeque<String>,
    pointer: DevicePoint,
    modifiers: Modifiers,
    pixels: Vec<u8>,
    /// The pages' sound level, for the thread that sets it ([`sound`]).
    sound: mpsc::Sender<audio::Level>,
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

    fn handle(&mut self, message: ToHost) -> bool {
        let quote = |value: &str| serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into());
        match message {
            ToHost::Page {
                resource,
                version,
                root,
                index,
            } => {
                if self
                    .sites
                    .get(&resource)
                    .is_some_and(|(_, v)| *v == version)
                {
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
                let entry = index.page.clone();
                let page = Page::open(std::path::Path::new(&root), &resource, &version, index);
                match self.web.serve_page(page) {
                    Ok(site) => {
                        let url = site.url(&entry);
                        self.sites.insert(resource.clone(), (site, version));
                        self.run(format!("__nui.add({}, {})", quote(&resource), quote(&url)));
                    }
                    Err(error) => self
                        .delegate
                        .note(format!("{resource}: its page cannot be served: {error}")),
                }
            }
            ToHost::Unload { resource } => {
                if self.sites.remove(&resource).is_some() {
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
            ToHost::Reply { id, status, body } => self.web.reply(id, status, body),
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
        self.webview.paint();
        let size = self.context.size2d().to_i32();
        let Some(image) = self.context.read_to_image(DeviceIntRect::from_size(size)) else {
            return;
        };
        let (width, height) = (image.width(), image.height());
        // The engine's picture is RGBA, premultiplied; the game wants BGRA.
        self.pixels.clear();
        self.pixels.extend_from_slice(image.as_raw());
        let mut visible = false;
        for pixel in self.pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            visible |= pixel[3] != 0;
        }
        self.picture.write(width, height, visible, &self.pixels);
    }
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
}

fn main() {
    #[cfg(feature = "media")]
    prepare_media();
    let Some(arguments) = arguments() else {
        eprintln!(
            "romevi-nui is started by the game: --control <address> --token <secret> --frame <name> --width <w> --height <h>"
        );
        std::process::exit(2);
    };
    let fail = |what: &str, error: &dyn std::fmt::Display| -> ! {
        eprintln!("romevi-nui: {what}: {error}");
        std::process::exit(1);
    };
    let picture =
        Shared::open(&arguments.frame).unwrap_or_else(|e| fail("the picture's memory", &e));
    let stream =
        TcpStream::connect(&arguments.control).unwrap_or_else(|e| fail("reaching the game", &e));
    let _ = stream.set_nodelay(true);
    let mut output = stream
        .try_clone()
        .unwrap_or_else(|e| fail("reaching the game", &e));
    ipc::write(
        &mut output,
        &FromHost::Hello {
            token: arguments.token,
        },
    )
    .unwrap_or_else(|e| fail("greeting the game", &e));

    // The game's messages, read on a thread of their own; `None` when it is gone.
    let (to_host, messages) = mpsc::channel::<Option<ToHost>>();
    std::thread::spawn(move || {
        let mut input = BufReader::new(stream);
        loop {
            match ipc::read::<ToHost>(&mut input) {
                Ok(Some(message)) => {
                    if to_host.send(Some(message)).is_err() {
                        return;
                    }
                }
                _ => {
                    let _ = to_host.send(None);
                    return;
                }
            }
        }
    });
    let (callbacks, called) = mpsc::channel::<Callback>();
    let web = Web::new(callbacks).unwrap_or_else(|e| fail("starting", &e));
    let root = web
        .serve_root()
        .unwrap_or_else(|e| fail("serving the pages", &e));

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
        ..Preferences::default()
    };
    let servo = ServoBuilder::default()
        .preferences(preferences)
        .event_loop_waker(Box::new(Waker))
        .build();
    let delegate = Rc::new(Delegate::default());
    let webview = WebViewBuilder::new(&servo, context.clone())
        .delegate(delegate.clone())
        .url(
            root.url("")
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
        web,
        picture,
        sites: BTreeMap::new(),
        scripts: VecDeque::new(),
        pointer: DevicePoint::new(0.0, 0.0),
        modifiers: Modifiers::empty(),
        pixels: Vec::new(),
        sound: sound(),
    };
    'run: loop {
        servo.spin_event_loop();
        host.flush();
        loop {
            match messages.try_recv() {
                Ok(Some(message)) => {
                    if !host.handle(message) {
                        break 'run;
                    }
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => break 'run,
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        for callback in called.try_iter() {
            let sent = ipc::write(
                &mut output,
                &FromHost::Callback {
                    resource: callback.resource,
                    name: callback.name,
                    id: callback.id,
                    body: callback.body,
                },
            );
            if sent.is_err() {
                break 'run;
            }
        }
        let notes: Vec<String> = host.delegate.log.borrow_mut().drain(..).collect();
        for text in notes {
            if ipc::write(&mut output, &FromHost::Log { text }).is_err() {
                break 'run;
            }
        }
        host.publish();
        std::thread::sleep(Duration::from_millis(2));
    }
    drop(root);
    // The engine's threads do not all end by themselves; the game is gone, so is this.
    std::process::exit(0);
}
