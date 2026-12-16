// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's voice: three background workers.
//!
//! - **capture** records while push to talk is held, encodes each 40 ms frame and offers it
//!   to the network worker;
//! - **network** runs the voice channel ([`Client`]): every 40 ms one exchange that sends at
//!   most one fresh packet and brings back what waits for this player;
//! - **playback** decodes what came back, keeps a short queue per speaker, and mixes everyone
//!   audible into one stereo frame placed by the scene.
//!
//! Every queue between them is bounded and drops instead of waiting: late voice is worth
//! nothing, and no worker may hold up another (or the game).
use std::{
    io::{Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::sync_channel,
    },
    thread,
    time::Duration,
};

use crate::{VoiceError, client::Client, state::Voice};

mod capture;
mod mixer;
mod network;

/// One exchange with the server per captured frame.
const TICK: Duration = Duration::from_millis(crate::FRAME_MS as u64);
/// Audio older than this is not sent or played any more.
const STALE: Duration = Duration::from_millis(200);
/// Captured packets waiting for the network worker.
const OUTGOING_QUEUE: usize = 4;
/// Received packets waiting for the playback worker.
const INCOMING_QUEUE: usize = 12;

/// One voice per process.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// What voice needs to start.
pub struct Options<S> {
    /// A new stream of the game's connection to the server: the voice channel.
    pub stream: S,
    /// The session protocol version.
    pub version: String,
    /// The key that talks, as the player should read it.
    pub talk_key: String,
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

/// Starts voice: the playback, capture and network workers. Call it once the player turned
/// voice on and the game joined a server; there is one voice per process. The launcher's
/// switch for it is `ROMEVI_PROXIMITY_VOICE` (`1` on, `0` off), which the caller reads.
pub fn start<S>(voice: Arc<Voice>, options: Options<S>) -> Result<Handle, VoiceError>
where
    S: Read + Write + Send + 'static,
{
    if !cfg!(windows) {
        return Err(VoiceError::Start("voice needs Windows audio".into()));
    }
    if RUNNING.swap(true, Ordering::AcqRel) {
        return Err(VoiceError::Start("voice is already running".into()));
    }
    let Options {
        stream,
        version,
        talk_key,
    } = options;
    let run = voice.started(format!("Voice is connecting. Hold {talk_key} to talk."));
    let handle = Handle {
        worker: Worker {
            voice,
            stop: Arc::new(AtomicBool::new(false)),
            run,
        },
    };
    let (outgoing, to_send) = sync_channel(OUTGOING_QUEUE);
    let (incoming, to_play) = sync_channel(INCOMING_QUEUE);
    // Should a thread not start, dropping the handle stops the ones that did.
    spawn("voice playback", &handle.worker, move |w| {
        mixer::play(&w, &to_play)
    })?;
    spawn("voice capture", &handle.worker, move |w| {
        capture::record(&w, &outgoing)
    })?;
    spawn("voice network", &handle.worker, move |w| {
        let client = Client::attach_over(stream, &version);
        network::exchange(&w, client, &talk_key, &to_send, &incoming)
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
