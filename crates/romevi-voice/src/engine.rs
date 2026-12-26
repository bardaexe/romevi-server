// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's voice: three background workers.
//!
//! - **capture** records while the microphone should be open ([`Voice`] says when), passes
//!   each 40 ms frame through the game's capture stage, encodes what goes out and sends it at
//!   once on the voice channel ([`Client`]): no queue, no other thread;
//! - **receive** waits on the voice channel and hands each frame of others to playback as it
//!   arrives;
//! - **playback** decodes what came, keeps a short queue per speaker, passes each voice through
//!   the game's playback stage, and mixes everyone audible into one stereo frame placed by the
//!   scene.
//!
//! Every queue between them is bounded and drops instead of waiting: late voice is worth
//! nothing, and no worker may hold up another (or the game).
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::sync_channel,
    },
    thread,
    time::Duration,
};

use crate::{
    VoiceError,
    client::{Client, Transport},
    microphone::Microphones,
    stages::{CaptureStage, PlaybackStage},
    state::Voice,
};

mod capture;
mod mixer;
mod output;
mod receive;

/// One captured or played frame.
const TICK: Duration = Duration::from_millis(crate::FRAME_MS as u64);
/// Audio older than this is not sent or played any more.
const STALE: Duration = Duration::from_millis(200);
/// Received packets waiting for the playback worker.
const INCOMING_QUEUE: usize = 12;

/// One voice per process.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// What voice needs to start.
pub struct Options<T> {
    /// The `VOICE` lane of the game's connection to the server.
    pub transport: T,
    /// The PC's microphones ([`crate::microphone::of_windows`]).
    pub microphones: Box<dyn Microphones>,
    /// What the game does to speech between the microphone and the encoder.
    pub capture: Box<dyn CaptureStage>,
    /// What the game does to voices between the decoder and the speakers.
    pub playback: Box<dyn PlaybackStage>,
}

/// Running voice. Dropping it stops voice.
pub struct Handle {
    worker: Worker,
}

/// What every worker carries: the shared state, the stop flag, and the run it belongs to.
#[derive(Clone)]
struct Worker {
    voice: Arc<Voice>,
    stop: Arc<AtomicBool>,
    run: u64,
}

impl Worker {
    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn say(&self, message: String) {
        self.voice.say(self.run, message);
    }
}

/// Starts voice: the playback, capture and receive workers. Call it once the player turned
/// voice on and the game is on a server that hands voice on; there is one voice per process.
pub fn start<T: Transport>(voice: Arc<Voice>, options: Options<T>) -> Result<Handle, VoiceError> {
    if !cfg!(windows) {
        return Err(VoiceError::Start("voice needs Windows audio".into()));
    }
    if RUNNING.swap(true, Ordering::AcqRel) {
        return Err(VoiceError::Start("voice is already running".into()));
    }
    let Options {
        transport,
        mut microphones,
        capture,
        playback,
    } = options;
    let run = voice.started("Voice is on.".to_owned());
    let handle = Handle {
        worker: Worker {
            voice,
            stop: Arc::new(AtomicBool::new(false)),
            run,
        },
    };
    let client = Client::new(transport);
    let (incoming, to_play) = sync_channel(INCOMING_QUEUE);
    // Should a thread not start, dropping the handle stops the ones that did.
    spawn("voice playback", &handle.worker, move |w| {
        mixer::play(&w, &to_play, playback)
    })?;
    let sender = client.clone();
    spawn("voice capture", &handle.worker, move |w| {
        capture::record(&w, &sender, capture, microphones.as_mut())
    })?;
    spawn("voice receive", &handle.worker, move |w| {
        receive::exchange(&w, &client, &incoming)
    })?;
    Ok(handle)
}

fn spawn(
    name: &str,
    worker: &Worker,
    body: impl FnOnce(Worker) + Send + 'static,
) -> Result<(), VoiceError> {
    let worker = worker.clone();
    thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || body(worker))
        .map(drop)
        .map_err(|e| VoiceError::Start(e.to_string()))
}

impl Drop for Handle {
    /// Tells every worker to stop and returns at once: a worker waiting on a device or the
    /// network ends when that wait does, and then changes nothing.
    fn drop(&mut self) {
        self.worker.stop.store(true, Ordering::Release);
        self.worker.voice.stopped();
        RUNNING.store(false, Ordering::Release);
    }
}
