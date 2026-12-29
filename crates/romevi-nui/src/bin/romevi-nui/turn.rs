// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The host's loop, one turn at a time: what the game said, the picture read back and handed
//! over, and the word to the game that the loop is alive.

use romevi_nui::{
    audio,
    ipc::{self, FromHost, ToHost},
    web::Answer,
};
use std::{
    fs::File,
    io::BufReader,
    sync::{
        Mutex, OnceLock, PoisonError, TryLockError,
        atomic::{AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, RecvTimeoutError},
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
        views_seen: true,
    }
}

/// Once a second, on a thread of its own: [`heartbeat_word`] to the game. It stops when the
/// game is gone.
pub(super) fn heartbeat() {
    let spawned = std::thread::Builder::new()
        .name("romevi-nui-alive".into())
        .spawn(|| {
            use windows::Win32::System::Threading::{
                GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
            };
            // It runs a moment each second, also when the rest waits for a processor.
            // SAFETY: this thread's own pseudo-handle.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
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
                self.presses.focus(&resource, false);
                self.focused.remove(&resource);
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
            ToHost::Press { view, press } => self.views.press(view, press),
            ToHost::ViewClose { view } => self.views.close(view),
            ToHost::Focus {
                resource,
                focus,
                cursor,
            } => self.focus(resource, focus, cursor),
            ToHost::ViewFocus { .. } => self.views.focus(&message),
            ToHost::ViewSeen { view, seen } => self.views.seen(view, seen),
            ToHost::Reply { id, status, body } => {
                if let Some((load, _)) = self.calls.remove(&id) {
                    Self::respond(load, Answer::json(status, &body));
                }
            }
            ToHost::Audio { volume, muted } => {
                let _ = self.sound.send(audio::Level { volume, muted });
            }
            ToHost::Sound { memory } => record_sound(memory),
            ToHost::Resize { width, height } => self.resize(width, height),
            input @ (ToHost::MouseMove { .. }
            | ToHost::MouseLeave
            | ToHost::MouseButton { .. }
            | ToHost::Wheel { .. }
            | ToHost::Key { .. }) => self.input(&input),
            ToHost::Frame { at } => {
                let at = moment(at);
                self.frames.presented(at, self.canvas.room());
                self.views.presented(at);
            }
            ToHost::Quit => return false,
        }
        true
    }

    /// `resource`'s page is given the keyboard, the mouse (`cursor`) or both, or gives them back. A
    /// page with the mouse alone takes the clicks and none of the keys (`root.html`).
    fn focus(&mut self, resource: String, focus: bool, cursor: bool) {
        self.presses.focus(&resource, focus);
        let name = serde_json::to_string(&resource).unwrap_or_else(|_| "\"\"".into());
        self.run(format!("__nui.focus({name}, {focus}, {cursor})"));
        if focus || cursor {
            self.focused.insert(resource);
        } else {
            self.focused.remove(&resource);
        }
    }

    /// The mouse or a key: the view's that has the player's hands, else the screen's pages'.
    fn input(&mut self, input: &ToHost) {
        if self.views.input(input) {
            return;
        }
        if matches!(input, ToHost::Key { down: true, .. }) {
            self.presses.pressed();
        }
        self.hands.take(&self.canvas.webview, input);
    }

    /// The game's picture is this large now.
    fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = clamp(width, height);
        let size = dpi::PhysicalSize::new(width, height);
        if self.canvas.context.size() != size {
            self.canvas.webview.resize(size);
            self.delegate.dirty.set(true);
        }
    }

    /// Hand the engine's new picture of the screen's pages to the game.
    pub(super) fn publish(&mut self) {
        let now = Instant::now();
        if !self.delegate.dirty.get() || !self.frames.may(now) || !self.canvas.room() {
            return;
        }
        self.delegate.dirty.set(false);
        self.canvas
            .publish(0, &self.delegate.log, self.stats.as_mut());
        self.frames.made(now);
    }

    /// How often pictures are made from now on, and whether the game is to tell of its frames.
    pub(super) fn keep_pace(&mut self) {
        let now = Instant::now();
        let picture = &self.canvas.picture;
        self.frames.limit(if !self.focused.is_empty() {
            HANDS_ON
        } else if picture.peek().is_some_and(|picture| picture.visible) {
            LOOKED_AT
        } else {
            UNSEEN
        });
        if let Some(said) = self.frames.turn(now) {
            self.delegate.note(said);
        }
        let views = self.views.keep_pace(now);
        picture.want_frames(self.frames.wanted(now) || views);
    }

    /// Hand over the pictures that have come from the graphics card. Whether others are on their way.
    fn collect(&mut self) -> bool {
        if let Some(took) = self.canvas.collect(self.stats.as_mut()) {
            self.frames.handed(took);
        }
        self.views.collect() || self.canvas.awaits()
    }

    /// Rest until the next turn, or the next word. `false` when the game said to quit or is gone.
    pub(super) fn rest(&mut self, messages: &mpsc::Receiver<Words>) -> bool {
        if self.collect() || self.delegate.dirty.get() || self.views.dirty() {
            // What came meanwhile is heard in the next turn.
            nap();
            return true;
        }
        match messages.recv_timeout(TURN_REST) {
            Ok(words) => self.hear(words),
            Err(RecvTimeoutError::Timeout) => true,
            Err(RecvTimeoutError::Disconnected) => false,
        }
    }

    /// One of the game's words, or the engine's. `false` when the game said to quit or is gone.
    fn hear(&mut self, words: Words) -> bool {
        match words {
            Words::Said(ToHost::File { id, size }, bytes) => {
                self.file(id, if size.is_some() { bytes } else { None });
            }
            Words::Said(message, _) => {
                let input = matches!(
                    message,
                    ToHost::MouseMove { .. }
                        | ToHost::MouseLeave
                        | ToHost::MouseButton { .. }
                        | ToHost::Wheel { .. }
                        | ToHost::Key { .. }
                );
                if let Some(stats) = self.stats.as_mut().filter(|_| input) {
                    stats.input(Instant::now());
                }
                return self.handle(message);
            }
            Words::Woken => self.waker.heard(),
            Words::Gone => return false,
        }
        true
    }
}

/// What the loop has to tell the game, its notes among it, written to the game. `false` when
/// the game is gone.
pub(super) fn tell(host: &mut Host) -> bool {
    if let Some(note) = host.stats.as_mut().and_then(Stats::note) {
        host.delegate.note(note);
    }
    let mut notes: Vec<String> = host.delegate.log.take();
    notes.extend(host.views.notes());
    host.outbox
        .extend(notes.into_iter().map(|text| FromHost::Log { text }));
    #[cfg(feature = "media")]
    host.outbox.extend(
        romevi_nui::h264::notes()
            .into_iter()
            .chain(romevi_nui::sound_tap::notes())
            .chain(romevi_nui::jpeg::notes())
            .map(|text| FromHost::Log { text }),
    );
    say_all(&std::mem::take(&mut host.outbox))
}

/// `messages` written on the control pipe, in one go. `false` when its other end is gone.
pub(super) fn say_all<Word: serde::Serialize>(messages: &[Word]) -> bool {
    if messages.is_empty() {
        return true;
    }
    let Some(output) = OUTPUT.get() else {
        return false;
    };
    let mut output = output.lock().unwrap_or_else(PoisonError::into_inner);
    messages
        .iter()
        .all(|message| ipc::write(&mut *output, message).is_ok())
}

/// What the main loop waits for.
pub(super) enum Words {
    /// One of the game's words, a file's bytes with its line.
    Said(ToHost, Option<Vec<u8>>),
    /// The engine has something to do.
    Woken,
    /// The game is gone.
    Gone,
}

/// The words that came since the last look, handed to the host: of the mouse's moves in a row only
/// the last. `false` when the game said to quit or is gone.
pub(super) fn take(host: &mut Host, messages: &mpsc::Receiver<Words>) -> bool {
    let mut moved = None;
    loop {
        let words = match messages.try_recv() {
            Ok(words) => words,
            Err(mpsc::TryRecvError::Empty) => break,
            Err(mpsc::TryRecvError::Disconnected) => return false,
        };
        match words {
            Words::Said(ToHost::MouseMove { .. }, _) => moved = Some(words),
            Words::Woken | Words::Said(ToHost::Frame { .. }, _) => {
                if !host.hear(words) {
                    return false;
                }
            }
            // The mouse is where it was before what comes now.
            _ => {
                if !moved.take().is_none_or(|moved| host.hear(moved)) || !host.hear(words) {
                    return false;
                }
            }
        }
    }
    moved.is_none_or(|moved| host.hear(moved))
}

/// The game's words from `input`, read on a thread of their own, and what wakes the loop that waits
/// for them.
pub(super) fn listen(input: File) -> (mpsc::Receiver<Words>, Waker) {
    let (to_host, messages) = mpsc::channel::<Words>();
    let woken = to_host.clone();
    let waker = Waker::new(move || {
        let _ = woken.send(Words::Woken);
    });
    std::thread::spawn(move || {
        let mut input = BufReader::new(input);
        loop {
            let words = match ipc::read::<ToHost>(&mut input) {
                Ok(Some(ToHost::File {
                    id,
                    size: Some(size),
                })) => match ipc::read_bytes(&mut input, size) {
                    Ok(bytes) => Words::Said(
                        ToHost::File {
                            id,
                            size: Some(size),
                        },
                        Some(bytes),
                    ),
                    Err(_) => Words::Gone,
                },
                Ok(Some(message)) => Words::Said(message, None),
                _ => Words::Gone,
            };
            let end = matches!(words, Words::Gone);
            if to_host.send(words).is_err() || end {
                return;
            }
        }
    });
    (messages, waker)
}

/// The pages' sound goes into the memory with this handle from now on too: a recording of the game
/// runs. None ends it.
fn record_sound(memory: Option<u64>) {
    let memory = memory.and_then(|handle| romevi_nui::sound::Memory::from_handle(handle).ok());
    #[cfg(feature = "media")]
    romevi_nui::sound_tap::take(memory);
    // A host without sound has none to give: the memory goes at once.
    #[cfg(not(feature = "media"))]
    drop(memory);
}
