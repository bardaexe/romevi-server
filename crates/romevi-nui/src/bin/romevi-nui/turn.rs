// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The host's loop, one turn at a time: what the game said, the picture read back and handed
//! over, and the word to the game that the loop is alive.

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

use super::*;

/// How long a page waits for the server's answer to a callback.
pub(super) const CALLBACK_TIMEOUT: Duration = Duration::from_secs(30);

/// The pipe to the game: the main loop's words, the heartbeat's and a panic's, a line each.
pub(super) static OUTPUT: OnceLock<Mutex<File>> = OnceLock::new();
/// When this program started: what [`TURNED`] counts from.
pub(super) static BORN: OnceLock<Instant> = OnceLock::new();
/// When the main loop last finished a turn, in milliseconds since [`BORN`]; 0: not yet.
pub(super) static TURNED: AtomicU64 = AtomicU64::new(0);
/// The step of a turn the main loop is in ([`Phase`]).
pub(super) static PHASE: AtomicUsize = AtomicUsize::new(Phase::Start as usize);

/// The steps of a turn of the main loop, in the order of `ipc::PHASES`, which names them.
#[derive(Clone, Copy)]
pub(super) enum Phase {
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
pub(super) fn phase(phase: Phase) {
    PHASE.store(phase as usize, Ordering::Relaxed);
}

pub(super) fn since_born() -> u64 {
    BORN.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Write `message` to the game; an error when it is gone.
pub(super) fn say(message: &FromHost) -> std::io::Result<()> {
    let output = OUTPUT
        .get()
        .ok_or_else(|| std::io::Error::other("no pipe to the game"))?;
    let mut output = output.lock().unwrap_or_else(PoisonError::into_inner);
    ipc::write(&mut *output, message)
}

/// What the heartbeat says now: how long ago the main loop finished a turn, and where it is.
/// Until its first turn is done, the program's age and `start`.
pub(super) fn heartbeat_word() -> FromHost {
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
pub(super) fn heartbeat() {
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
pub(super) fn report_panics() {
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

impl Host {
    pub(super) fn handle(&mut self, message: ToHost) -> bool {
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
    pub(super) fn publish(&mut self) {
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
    pub(super) fn read_direct(&mut self) -> Option<(Instant, Instant)> {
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
pub(super) enum Read {
    /// As BGRA, top row first, straight into the shared memory (ANGLE).
    Straight,
    /// As BGRA, the rows turned over as they are handed over (desktop OpenGL).
    Turned,
    /// The engine's own way.
    Engine,
}

impl Read {
    /// What the engine's graphics `gl` (current) can do.
    pub(super) fn of(gl: &dyn gleam::gl::Gl) -> Read {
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
pub(super) fn shows(bgra: &[u8]) -> bool {
    let (words, rest) = bgra.as_chunks::<8>();
    // The alpha of two pixels in each eight bytes.
    words
        .iter()
        .any(|word| u64::from_le_bytes(*word) & 0xff00_0000_ff00_0000 != 0)
        || rest.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0)
}

/// The game's words as the reading thread hands them over (a file's bytes with its line);
/// `None` when the game is gone.
pub(super) type Words = Option<(ToHost, Option<Vec<u8>>)>;

/// The game's words that came since the last look, handed to the host. `false` when the game
/// said to quit or is gone.
pub(super) fn take(host: &mut Host, messages: &mpsc::Receiver<Words>) -> bool {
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
