// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A recording of the game's picture (`player:RecordScreen`): the frames as the game drew them,
//! without any page of the server's or of ours (`crate::pages::screen_grab`), taken only while
//! the captures' sign was drawn lately (`crate::pages::capture::sign::seen`), made NV12
//! ([`convert`]), encoded by Windows' H.264 encoder or, on a PC without a working one, by the
//! game's own Motion JPEG encoder within the same bitrate ([`encoder`], [`choice`], [`budget`]),
//! and written as fragmented MP4 (`romevi_session::mp4`), whose parts go to the upload as they
//! are made. All of it runs on the recording's own thread; the present only copies the frames.
//! No sound.

mod budget;
mod choice;
mod convert;
mod encoder;
mod job;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use romevi_session::record::End;
use romevi_session::screen::Video;

use super::upload::Upload;
use crate::pages::screen_grab;
use job::Job;

/// How long the encoder has to start before the recording is refused.
const START_PATIENCE: Duration = Duration::from_secs(5);

/// What the recording's thread and its owner share.
#[derive(Default)]
pub(super) struct Shared {
    pub(super) stop: AtomicBool,
    /// How it went wrong, if it did.
    broken: Mutex<Option<End>>,
}

impl Shared {
    pub(super) fn broke(&self, end: End, why: &str) {
        tracing::info!("capture: a screen recording ended: {why}");
        self.broken
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert(end);
    }
}

/// One recording of the screen under way.
pub(crate) struct Recorder {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Recorder {
    /// Recording `id` of the screen with `video`'s picture, its parts to `upload`; or why it
    /// cannot be made (the game shows no picture yet, it draws in HDR).
    pub(crate) fn start(id: u64, video: Video, upload: Arc<Upload>) -> Result<Self, String> {
        let shown = screen_grab::shown().ok_or("the game shows no picture yet")?;
        if shown.hdr {
            return Err("the game draws in HDR, which cannot be recorded".to_owned());
        }
        let shared = Arc::new(Shared::default());
        let (started, answer) = mpsc::channel();
        let theirs = Arc::clone(&shared);
        let job = Job {
            id,
            video,
            shown: (shown.width, shown.height),
            upload,
            shared: theirs,
        };
        let thread = std::thread::Builder::new()
            .name("romevi-screen-recording".into())
            .spawn(move || job.run(&started))
            .map_err(|_| "the recording could not be made".to_owned())?;
        let made = answer
            .recv_timeout(START_PATIENCE)
            .unwrap_or_else(|_| Err("the encoder did not start in time".to_owned()));
        let recorder = Self {
            shared,
            thread: Some(thread),
        };
        match made {
            Ok(()) => Ok(recorder),
            Err(why) => {
                recorder.finish();
                Err(why)
            }
        }
    }

    /// How it went wrong, if it did: the recording ends.
    pub(crate) fn broken(&self) -> Option<End> {
        *self
            .shared
            .broken
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The recording ends: its last parts are queued, and the frames stop (after its thread,
    /// which asks for them).
    pub(crate) fn finish(mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        screen_grab::want(None);
    }
}
