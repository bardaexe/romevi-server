// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The voice's own thread while the game is on a server: it asks the launcher for the player's
//! voice settings every [`ASK_EVERY`], and starts or stops the engine as the settings, the seat
//! and the server say.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use romevi_voice::engine::{self, Handle, Options};

use crate::platform::launcher::{self, Link, Request};

use super::report::{self, Off, Summary};
use super::settings::{self, Settings};
use super::{CARRIER, TALK_KEY, VOICE, speech};

/// How often the launcher is asked for the settings (a change reaches the game within this).
const ASK_EVERY: Duration = Duration::from_secs(1);

/// The settings thread; stopped by [`Running::finish`] or when dropped.
pub(crate) struct Running {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Running {
    /// Stops voice and waits for its settings thread (at most one wait of [`ASK_EVERY`]).
    pub(crate) fn finish(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Starts the settings thread for this session.
pub(crate) fn start(link: Link, counter: Arc<AtomicU64>) -> Running {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let worker = std::thread::Builder::new()
        .name("romevi-voice-settings".into())
        .spawn(move || run(&link, &counter, &flag))
        .inspect_err(|error| tracing::warn!("voice: could not start: {error}"))
        .ok();
    Running { stop, worker }
}

/// What the thread keeps between its turns.
struct Life {
    settings: Settings,
    /// Why the launcher's last answer was refused, so each reason is logged once.
    refused: Option<String>,
    /// The launcher was found to have no voice settings (logged once).
    told_old: bool,
    /// The last decision, so each change is logged once.
    decided: Option<Result<(), Off>>,
    engine: Option<Handle>,
    summary: Option<Summary>,
    /// The engine's last message, so each new one is logged once.
    message: String,
}

fn run(link: &Link, counter: &AtomicU64, stop: &AtomicBool) {
    let mut life = Life {
        settings: Settings::defaults(crate::platform::target::proximity_voice()),
        refused: None,
        told_old: false,
        decided: None,
        engine: None,
        summary: None,
        message: String::new(),
    };
    life.apply();
    while !stop.load(Ordering::Relaxed) {
        life.ask(link, counter);
        life.reconcile();
        life.report(Instant::now());
        std::thread::sleep(ASK_EVERY);
    }
    if life.engine.take().is_some() {
        tracing::info!("voice: stopped (left the server)");
    }
}

impl Life {
    /// The settings go to the engine and the talk key.
    fn apply(&self) {
        TALK_KEY.store(self.settings.key, Ordering::Relaxed);
        VOICE.set_settings(self.settings.engine.clone());
    }

    fn ask(&mut self, link: &Link, counter: &AtomicU64) {
        let number = counter.fetch_add(1, Ordering::AcqRel) + 1;
        match link.request(number, &Request::VoiceSettings) {
            Ok(value) => match settings::parse(&value) {
                Ok(settings) => {
                    self.refused = None;
                    if settings != self.settings {
                        self.settings = settings;
                        self.apply();
                        tracing::info!("{}", report::settings(&self.settings));
                    }
                }
                Err(why) => {
                    let why = why.to_string();
                    if self.refused.as_ref() != Some(&why) {
                        tracing::warn!("voice: settings refused: {why}");
                        self.refused = Some(why);
                    }
                }
            },
            Err(launcher::Error::Refused(_)) if !self.told_old => {
                self.told_old = true;
                tracing::info!(
                    "voice: the launcher has no voice settings (update it); defaults in use"
                );
            }
            // Not answering now: the last settings stay.
            Err(_) => {}
        }
    }

    /// Starts or stops the engine as the settings, the seat and the server say.
    fn reconcile(&mut self) {
        let server_has_voice = crate::platform::features::current().is_some_and(|f| f.voice);
        let decided =
            report::should_run(self.settings.enabled, CARRIER.is_seated(), server_has_voice);
        let changed = self.decided != Some(decided);
        match decided {
            Ok(()) if self.engine.is_none() => {
                let options = Options {
                    transport: &CARRIER,
                    microphones: romevi_voice::microphone::of_windows(),
                    capture: Box::new(speech::Capture::default()),
                    playback: Box::new(speech::Playback::default()),
                };
                match engine::start(Arc::clone(&VOICE), options) {
                    Ok(handle) => {
                        self.engine = Some(handle);
                        self.summary = Some(Summary::new(Instant::now(), VOICE.counters()));
                        tracing::info!("{}", report::on(&self.settings));
                    }
                    Err(error) if changed => tracing::warn!("voice: could not start: {error}"),
                    Err(_) => {}
                }
            }
            Ok(()) => {}
            Err(why) => {
                let stopped = self.engine.take().is_some();
                self.summary = None;
                if stopped || changed {
                    tracing::info!("{}", report::off(why));
                }
            }
        }
        self.decided = Some(decided);
    }

    /// The engine's new message, and the counts once a minute.
    fn report(&mut self, now: Instant) {
        if self.engine.is_none() {
            return;
        }
        let message = VOICE.status().message;
        if message != self.message {
            tracing::info!("voice: {message}");
            self.message = message;
        }
        if let Some(summary) = &mut self.summary
            && let Some(line) = summary.line(now, VOICE.counters())
        {
            tracing::info!("{line}");
        }
    }
}
