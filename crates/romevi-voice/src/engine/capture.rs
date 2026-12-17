// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The capture worker: the microphone is open only while push to talk is held.
use std::{
    sync::mpsc::SyncSender,
    thread,
    time::{Duration, Instant},
};

use super::Worker;
use crate::{codec::Encoder, device::Microphone, packet::Packet, state::level};

/// How often an idle worker looks at push to talk again.
const IDLE: Duration = Duration::from_millis(10);

pub(super) fn record(worker: &Worker, outgoing: &SyncSender<(Instant, Packet)>) {
    let mut encoder = match Encoder::new() {
        Ok(encoder) => encoder,
        Err(error) => {
            if !worker.stopping() {
                worker
                    .voice
                    .capture_failed(worker.run, format!("Voice cannot encode speech: {error}."));
            }
            return;
        }
    };
    let mut microphone: Option<Microphone> = None;
    // Every frame sent takes the next number, whether or not it reaches the server.
    // A datagram's sequence is never 0.
    let mut sequence: u32 = 1;
    // After a failure, nothing is captured until push to talk is let go and pressed again.
    let mut failed = false;
    let fail = |message: String| {
        if !worker.stopping() {
            worker.voice.capture_failed(worker.run, message);
        }
    };
    while !worker.stopping() {
        if failed || !worker.voice.wants_capture() {
            microphone = None;
            failed &= worker.voice.is_held();
            thread::sleep(IDLE);
            continue;
        }
        let device = match &mut microphone {
            Some(device) => device,
            None => match Microphone::open() {
                Ok(device) => microphone.insert(device),
                Err(error) => {
                    fail(format!("The microphone did not open: {error}."));
                    failed = true;
                    continue;
                }
            },
        };
        let frame = match device.read() {
            Ok(frame) => frame,
            Err(error) => {
                fail(format!("The microphone stopped: {error}."));
                microphone = None;
                failed = true;
                continue;
            }
        };
        let captured = Instant::now();
        // Let go while this frame was recorded: it is not sent.
        if !worker.voice.captured(worker.run, level(&frame)) {
            continue;
        }
        let number = sequence;
        sequence = sequence.wrapping_add(1).max(1);
        match encoder.encode(&frame, number) {
            // A full queue means the network is behind: this frame is already too late.
            Ok(packet) => {
                let _ = outgoing.try_send((captured, packet));
            }
            Err(error) => {
                fail(format!("Voice cannot encode speech: {error}."));
                microphone = None;
                failed = true;
            }
        }
    }
}
