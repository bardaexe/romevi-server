// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::{conversation::Request, report};
use crate::{codec::Encoder, control, device::Input, packet::Packet};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
    time::{Duration, Instant},
};

pub(super) fn run(
    channels: (SyncSender<(Instant, Packet)>, SyncSender<Request>),
    stop: Arc<AtomicBool>,
    speech: bool,
) {
    let mut device = None;
    let mut recording = Vec::new();
    let mut capped = false;
    let mut sequence = 0u32;
    let mut encoder = match Encoder::new() {
        Ok(encoder) => encoder,
        Err(error) => {
            report(error.to_string());
            return;
        }
    };
    while !stop.load(Ordering::Acquire) {
        let active = {
            let state = control::state().lock().unwrap_or_else(|e| e.into_inner());
            state.held && state.status.enabled
        };
        if !active {
            device = None;
            capped = false;
            if speech && !recording.is_empty() {
                if channels
                    .1
                    .try_send(Request::Recognize(std::mem::take(&mut recording)))
                    .is_err()
                {
                    report("Speech busy; try again");
                }
            } else {
                recording.clear();
            }
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        if capped {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        if device.is_none() {
            match Input::open() {
                Ok(input) => device = Some(input),
                Err(error) => {
                    report(format!("Microphone unavailable: {error}"));
                    capped = true;
                    continue;
                }
            }
        }
        let Some(input) = &mut device else {
            continue;
        };
        match input.capture() {
            Ok(samples) => {
                let still_held = control::state()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .held;
                if !still_held {
                    continue;
                }
                control::state()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .status
                    .transmitting = true;
                if speech {
                    recording.extend_from_slice(&samples);
                }
                match encoder.encode(sequence, &samples) {
                    Ok(packet) => {
                        if channels.0.try_send((Instant::now(), packet)).is_err() { /* Stale real-time audio is dropped. */
                        }
                    }
                    Err(error) => {
                        report(error.to_string());
                        capped = true;
                    }
                }
                sequence = sequence.wrapping_add(1);
                if speech && recording.len() >= 48000 * 15 {
                    capped = true;
                    device = None;
                    control::state()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .status
                        .transmitting = false;
                    if channels
                        .1
                        .try_send(Request::Recognize(std::mem::take(&mut recording)))
                        .is_err()
                    {
                        report("Speech busy; try again");
                    } else {
                        report("Voice limit reached; release V before speaking again");
                    }
                }
            }
            Err(error) => {
                report(format!("Microphone capture failed: {error}"));
                device = None;
                capped = true;
            }
        }
    }
}
