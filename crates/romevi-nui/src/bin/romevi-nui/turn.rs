// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The host's loop, one turn at a time: what the game said, the picture read back and handed
//! over, and the word to the game that the loop is alive.

use romevi_nui::{
    audio,
    ipc::{self, FromHost, ToHost},
    web::Answer,
};
use servo::{
    DevicePoint, InputEvent, KeyState, KeyboardEvent, Location, Modifiers, MouseButton,
    MouseButtonAction, MouseButtonEvent, MouseMoveEvent, WheelDelta, WheelEvent, WheelMode,
};
use std::{
    fs::File,
    io::{BufReader, Write},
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

/// The first things the program does, before any thread: the connection guard (the program
/// connects only where pages may: [`romevi_nui::guard`]), then the time the heartbeat counts from.
pub(super) fn begin() {
    romevi_nui::guard::start();
    BORN.get_or_init(Instant::now);
}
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
            } => self.show_page(resource, version, &server, &index),
            // Its bytes came with it ([`Host::file`]).
            ToHost::File { .. } => {}
            ToHost::Unload { resource } => {
                self.views.unload(&resource);
                if self.versions.remove(&resource).is_some() {
                    self.pages.borrow_mut().remove(&resource);
                    self.run(format!("__nui.remove({})", quote(&resource)));
                }
            }
            ToHost::Message {
                resource,
                data,
                view: None,
            } => {
                self.run(format!("__nui.message({}, {data})", quote(&resource)));
            }
            ToHost::Message {
                resource,
                data,
                view: Some(view),
            } => self.views.message(view, &resource, &data),
            ToHost::View { .. } => match Order::of(message) {
                Ok(order) => self.views.order(&self.servo, order),
                Err(why) => self.delegate.note(why),
            },
            ToHost::ViewClose { view } => self.views.close(view),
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
                if self.canvas.context.size() != size {
                    self.canvas.webview.resize(size);
                    self.delegate.dirty.set(true);
                }
            }
            ToHost::MouseMove { x, y } => {
                self.pointer = DevicePoint::new(x, y);
                self.canvas
                    .webview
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
                self.canvas
                    .webview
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
                self.canvas
                    .webview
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
                self.canvas.webview.notify_input_event(InputEvent::Keyboard(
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

    /// Hand the engine's new picture of the screen's pages to the game.
    pub(super) fn publish(&mut self) {
        if !self.delegate.dirty.replace(false) {
            return;
        }
        self.canvas.publish(&self.delegate, self.stats.as_mut());
    }
}

/// What the loop has to tell the game, its notes among it, written to the game. `false` when
/// the game is gone.
pub(super) fn tell(host: &mut Host) -> bool {
    if let Some(note) = host.stats.as_mut().and_then(Stats::note) {
        host.delegate.note(note);
    }
    let mut notes: Vec<String> = host.delegate.log.borrow_mut().drain(..).collect();
    notes.extend(host.views.notes());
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
            return false;
        };
        let mut output = output.lock().unwrap_or_else(PoisonError::into_inner);
        for message in outbox {
            if ipc::write(&mut *output, &message).is_err() {
                return false;
            }
        }
        let _ = output.flush();
    }
    true
}

/// The game's words as the reading thread hands them over (a file's bytes with its line);
/// `None` when the game is gone.
pub(super) type Words = Option<(ToHost, Option<Vec<u8>>)>;

/// The game's words that came since the last look, handed to the host. `false` when the game
/// said to quit or is gone.
pub(super) fn take(host: &mut Host, messages: &mpsc::Receiver<Words>) -> bool {
    // Whether input was handed over, for the time from input to picture.
    let mut input = false;
    loop {
        match messages.try_recv() {
            Ok(Some((ToHost::File { id, size }, bytes))) => {
                host.file(id, if size.is_some() { bytes } else { None });
            }
            Ok(Some((message, _))) => {
                input |= matches!(
                    message,
                    ToHost::MouseMove { .. }
                        | ToHost::MouseButton { .. }
                        | ToHost::Wheel { .. }
                        | ToHost::Key { .. }
                );
                if !host.handle(message) {
                    return false;
                }
            }
            Ok(None) | Err(mpsc::TryRecvError::Disconnected) => return false,
            Err(mpsc::TryRecvError::Empty) => {
                host.reach();
                if let Some(stats) = host.stats.as_mut().filter(|_| input) {
                    stats.input(Instant::now());
                }
                return true;
            }
        }
    }
}

/// The game's words from `input`, read on a thread of their own (a file's bytes with its
/// line); `None` when it is gone.
pub(super) fn listen(input: File) -> mpsc::Receiver<Words> {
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
    messages
}
