// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Named audio/network/speech workers with bounded queues; the title thread never waits.
use crate::{
    VoiceError,
    client::{Channel, Client},
    control,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};
#[cfg(windows)]
mod capture;
#[cfg(windows)]
mod conversation;
#[cfg(windows)]
mod playback;

pub struct Config {
    /// A new stream of the game's connection to the server, for the voice channel.
    pub channel: Box<dyn Channel>,
    /// The session protocol's version (`romevi_session::VERSION`).
    pub version: String,
    pub speech_home: PathBuf,
    pub task_file: PathBuf,
    pub companion: u64,
    pub companion_speech: bool,
}
pub struct Handle {
    stop: Arc<AtomicBool>,
}
impl Drop for Handle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        control::set_push_to_talk(false);
        let mut state = control::state().lock().unwrap_or_else(|e| e.into_inner());
        state.status.enabled = false;
        state.status.transmitting = false;
        state.scene = None;
        state.lips = None;
    }
}
pub(crate) fn report(message: impl Into<String>) {
    control::state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .status
        .message = message.into();
}

/// Start only after the owner enables voice and a gameplay session has joined.
/// Capture remains stopped until a focused push-to-talk press.
#[cfg(windows)]
pub fn start(config: Config) -> Result<Handle, VoiceError> {
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };
    let stop = Arc::new(AtomicBool::new(false));
    let (audio_tx, audio_rx) = mpsc::sync_channel(4);
    let (play_tx, play_rx) = mpsc::sync_channel(12);
    let (speech_tx, speech_rx) = mpsc::sync_channel(2);
    let handle = Handle {
        stop: Arc::clone(&stop),
    };
    {
        let mut state = control::state().lock().unwrap_or_else(|e| e.into_inner());
        if state.status.enabled {
            return Err(VoiceError::Speech("voice already started".into()));
        }
        state.status.enabled = true;
        state.status.message = "Voice connecting; hold V to talk".into();
    }
    let playing = Arc::clone(&stop);
    thread::Builder::new()
        .name("romevi-voice-output".into())
        .spawn(move || playback::run(play_rx, playing))?;
    let speaking = Arc::clone(&stop);
    let replies = play_tx.clone();
    let enabled = config.companion_speech;
    thread::Builder::new()
        .name("romevi-voice-speech".into())
        .spawn(move || {
            conversation::run(
                (config.speech_home, config.task_file, config.companion),
                speech_rx,
                (replies, speaking, enabled),
            )
        })?;
    let capturing = Arc::clone(&stop);
    thread::Builder::new()
        .name("romevi-voice-input".into())
        .spawn(move || capture::run((audio_tx, speech_tx), capturing, enabled))?;
    let network = Arc::clone(&stop);
    thread::Builder::new()
        .name("romevi-voice-network".into())
        .spawn(move || {
            let mut client = match Client::attach_over(config.channel, &config.version) {
                Ok(client) => client,
                Err(error) => {
                    report(format!(
                        "Proximity unavailable: {error}; local companion speech may still work"
                    ));
                    return;
                }
            };
            report("Voice connected; hold V to talk");
            let mut waiting = false;
            while !network.load(Ordering::Acquire) {
                let start = Instant::now();
                let positioned = control::state()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .scene
                    .as_ref()
                    .is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(2));
                let packet = audio_rx
                    .try_recv()
                    .ok()
                    .filter(|(at, _)| positioned && at.elapsed() < Duration::from_millis(200))
                    .map(|(_, packet)| packet);
                match client.exchange(packet.as_ref()) {
                    Ok(received) => {
                        if waiting {
                            report("Voice connected; hold V to talk");
                            waiting = false;
                        }
                        for audio in received {
                            if play_tx
                                .try_send(playback::Audio::Peer(Instant::now(), audio))
                                .is_err()
                            {
                                break;
                            }
                        }
                    }
                    Err(VoiceError::Position) => {
                        if !waiting {
                            report("Voice waiting for your world position");
                            waiting = true;
                        }
                    }
                    Err(error) => {
                        report(format!("Voice disconnected: {error}"));
                        break;
                    }
                }
                thread::sleep(
                    Duration::from_millis(crate::FRAME_MS).saturating_sub(start.elapsed()),
                );
            }
        })?;
    Ok(handle)
}

#[cfg(not(windows))]
pub fn start(_config: Config) -> Result<Handle, VoiceError> {
    Err(VoiceError::Speech(
        "Windows audio required for this prototype".into(),
    ))
}
