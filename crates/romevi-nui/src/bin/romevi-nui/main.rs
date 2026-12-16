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

mod engine;
mod input;
mod turn;

use engine::*;
use input::*;
use turn::*;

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
