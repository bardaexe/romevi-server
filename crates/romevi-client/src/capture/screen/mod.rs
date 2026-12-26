// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A recording of the game's picture (`player:RecordScreen`): the frames as the game drew them,
//! without any page of the server's or of ours (`crate::pages::screen_grab`), taken only while
//! the player is at the game (`crate::pages::capture::sight`), made NV12
//! ([`convert`]), encoded by Windows' H.264 encoder or, on a PC without a working one, by the
//! game's own Motion JPEG encoder within the same bitrate ([`encoder`], [`choice`], [`budget`]),
//! and written as fragmented MP4 (`romevi_session::mp4`), whose parts go to the upload as they
//! are made; with the game's sound beside it, if the script wants it ([`sound`]).
//!
//! All of it runs on the recording's own thread: the present only copies the frames, and the game
//! waits for nothing here. An encoder first proves itself on pictures of its own
//! ([`Recorder::ready`]); one that later gives nothing, or hangs, ends the recording
//! ([`Recorder::broken`]), and its thread is left behind.

mod budget;
mod choice;
mod convert;
mod encoder;
mod job;
mod sound;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use romevi_session::record::End;
use romevi_session::screen::Video;

use super::upload::Upload;
use crate::pages::screen_grab;
use encoder::Make;
use job::Job;

pub(crate) use sound::own_voice;

/// A recording whose thread said nothing this long ends: its encoder hangs.
const HANGS: Duration = Duration::from_secs(5);

/// What became of a recording's trial: it can start, without sound for a reason if it was to have
/// some, or why it cannot.
pub(crate) type Ready = Result<Option<String>, String>;

/// What the recording's thread and its owner share.
pub(super) struct Shared {
    pub(super) stop: AtomicBool,
    /// Whether the encoder proved itself (and why there is no sound, when it was to have some), or why
    /// there is none; none while it is tried.
    ready: Mutex<Option<Ready>>,
    /// How it went wrong, if it did.
    broken: Mutex<Option<End>>,
    /// When the thread last came round.
    beat: Mutex<Instant>,
}

/// What `slot` holds, to read or change.
fn open<T>(slot: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn new() -> Self {
        Self {
            stop: AtomicBool::new(false),
            ready: Mutex::new(None),
            broken: Mutex::new(None),
            beat: Mutex::new(Instant::now()),
        }
    }

    pub(super) fn answer(&self, ready: Ready) {
        *open(&self.ready) = Some(ready);
    }

    pub(super) fn broke(&self, end: End, why: &str) {
        let mut broken = open(&self.broken);
        if broken.is_none() {
            tracing::info!("capture: a screen recording ended: {why}");
            *broken = Some(end);
        }
    }

    pub(super) fn alive(&self, now: Instant) {
        *open(&self.beat) = now;
    }
}

/// One recording of the screen: its encoder being tried, or under way.
pub(crate) struct Recorder {
    shared: Arc<Shared>,
    video: Video,
}

impl Recorder {
    /// Recording `id` of the screen with `video`'s picture, with `sound` or without, its parts to
    /// `upload`: its encoders are tried beside the game from now on. Or why it cannot be made (the game shows no picture
    /// yet, it draws in HDR).
    pub(crate) fn start(
        id: u64,
        video: Video,
        sound: bool,
        upload: Arc<Upload>,
    ) -> Result<Self, String> {
        let shown = screen_grab::shown().ok_or("the game shows no picture yet")?;
        if shown.hdr {
            return Err("the game draws in HDR, which cannot be recorded".to_owned());
        }
        let shown = (shown.width, shown.height);
        let sound: Option<sound::Make> = sound.then_some(sound::start);
        Self::with(id, video, shown, upload, (encoder::windows, sound))
    }

    /// The same for a game that shows `shown`, with the encoder and the sound `make` and `sound` give.
    fn with(
        id: u64,
        video: Video,
        shown: (u32, u32),
        upload: Arc<Upload>,
        (make, sound): (Make, Option<sound::Make>),
    ) -> Result<Self, String> {
        let shared = Arc::new(Shared::new());
        let job = Job {
            id,
            video,
            shown,
            sound,
            upload,
            shared: Arc::clone(&shared),
        };
        std::thread::Builder::new()
            .name("romevi-screen-recording".into())
            .spawn(move || job.run(make))
            .map_err(|_| "the recording could not be made".to_owned())?;
        Ok(Self { shared, video })
    }

    /// Whether its encoder proved itself, or why it did not; none while it is still tried.
    pub(crate) fn ready(&self) -> Option<Ready> {
        open(&self.shared.ready).clone()
    }

    /// The frames come from now on.
    pub(crate) fn go(&self) {
        self.shared.alive(Instant::now());
        screen_grab::want(Some(Duration::from_secs(1) / self.video.fps.max(1)));
    }

    /// How it went wrong by `now`, if it did: the recording ends.
    pub(crate) fn broken(&self, now: Instant) -> Option<End> {
        let hangs = now.saturating_duration_since(*open(&self.shared.beat)) >= HANGS;
        if hangs {
            self.shared.broke(End::Failed, "its encoder hangs");
        }
        *open(&self.shared.broken)
    }

    /// The recording ends: the frames stop, and its thread queues the last parts. Nothing waits
    /// for it.
    pub(crate) fn finish(self) {
        screen_grab::want(None);
        sound::hush();
        self.shared.stop.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod fallback_tests;
