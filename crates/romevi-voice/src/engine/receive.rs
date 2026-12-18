// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The receive worker: waits on the voice channel and hands each frame of others to playback as
//! it arrives. A lost connection is said once; the worker keeps trying, since the seat comes back
//! after a reconnect.
use std::{
    sync::mpsc::SyncSender,
    thread,
    time::{Duration, Instant},
};

use super::{Worker, mixer::Arrival};
use crate::client::{Client, Transport};

/// How long one wait on the channel lasts: how soon a stopped worker notices.
const RECEIVE_WAIT: Duration = Duration::from_millis(100);

pub(super) fn exchange<T: Transport>(
    worker: &Worker,
    client: &Client<T>,
    incoming: &SyncSender<Arrival>,
) {
    let mut lost = false;
    while !worker.stopping() {
        let received = client.take(RECEIVE_WAIT, worker.voice.counting());
        if worker.stopping() {
            return;
        }
        match received {
            Ok(received) => {
                if lost {
                    lost = false;
                    worker.say("Voice is back.".to_owned());
                }
                let at = Instant::now();
                for received in received {
                    // Playback is behind: the rest would play too late.
                    if incoming.try_send(Arrival { at, received }).is_err() {
                        break;
                    }
                }
            }
            Err(error) => {
                if !lost {
                    lost = true;
                    worker.say(format!("Voice lost its connection: {error}."));
                }
                // The channel answers at once while there is no connection: wait as long here.
                thread::sleep(RECEIVE_WAIT);
            }
        }
    }
}
