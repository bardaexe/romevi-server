// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::{playback::Audio, report};
use crate::{control, speech::Speech};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender},
    },
    time::Duration,
};

pub(super) enum Request {
    Recognize(Vec<i16>),
}

pub(super) fn run(
    paths: (PathBuf, PathBuf, u64),
    receiver: Receiver<Request>,
    output: (SyncSender<Audio>, Arc<AtomicBool>, bool),
) {
    if !output.2 {
        return;
    }
    let speech = match Speech::new(&paths.0) {
        Ok(speech) => speech,
        Err(error) => {
            report(error.to_string());
            return;
        }
    };
    match speech.capabilities() {
        Ok(capabilities) => report(capabilities.trim()),
        Err(error) => report(error.to_string()),
    }
    let reply_path = paths.1.with_extension("reply.txt");
    let mut previous = std::fs::read_to_string(&reply_path).unwrap_or_default();
    let mut utterance = 0u64;
    while !output.1.load(Ordering::Acquire) {
        match receiver.recv_timeout(Duration::from_millis(50)) {
            Ok(Request::Recognize(samples)) => match speech.recognize(&samples) {
                Ok(Some(text)) => {
                    let near = control::state()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .scene
                        .as_ref()
                        .is_some_and(|(at, scene)| {
                            at.elapsed() < Duration::from_secs(2)
                                && scene.speakers.get(&paths.2).is_some_and(|speaker| {
                                    crate::codec::gains(
                                        (scene.listener, scene.heading),
                                        *speaker,
                                        10.0,
                                    )
                                    .iter()
                                    .any(|gain| *gain > 0.0)
                                })
                        });
                    if near {
                        if let Err(error) = std::fs::write(&paths.1, text.as_bytes()) {
                            report(format!("Companion task write failed: {error}"));
                        } else {
                            report("Companion heard your English message");
                        }
                    } else {
                        report("Move within 10 metres of your companion to speak to it");
                    }
                }
                Ok(None) => report("No clear English speech recognized"),
                Err(error) => report(error.to_string()),
            },
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let direct = control::state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reply
            .take();
        let changed = match std::fs::metadata(&reply_path) {
            Ok(meta) if meta.len() <= 1024 => match std::fs::read_to_string(&reply_path) {
                Ok(text) if text != previous => {
                    previous = text.clone();
                    Some(text)
                }
                _ => None,
            },
            _ => None,
        };
        if let Some(text) = direct.or(changed).filter(|text| !text.trim().is_empty()) {
            match speech.synthesize(text.trim()) {
                Ok(speech) => {
                    utterance = utterance.wrapping_add(1);
                    if output
                        .0
                        .try_send(Audio::Companion {
                            speaker: paths.2,
                            utterance,
                            speech,
                        })
                        .is_err()
                    {
                        report("Voice output busy; reply dropped");
                    }
                }
                Err(error) => report(error.to_string()),
            }
        }
    }
}
