// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The network worker: one exchange with the server every 40 ms.
use std::{
    io::{Read, Write},
    sync::mpsc::{Receiver, SyncSender},
    thread,
    time::Instant,
};

use super::{STALE, TICK, Worker, mixer::Arrival};
use crate::{VoiceError, client::Client, packet::Packet};

pub(super) fn exchange<S: Read + Write>(
    worker: &Worker,
    client: Result<Client<S>, VoiceError>,
    talk_key: &str,
    outgoing: &Receiver<(Instant, Packet)>,
    incoming: &SyncSender<Arrival>,
) {
    let mut client = match client {
        Ok(client) => client,
        Err(error) => {
            if !worker.stopping() {
                worker.say(format!("Proximity voice is unavailable here: {error}."));
            }
            return;
        }
    };
    let connected = format!("Voice is connected. Hold {talk_key} to talk.");
    worker.say(connected.clone());
    // The server has no position for this player: said once, until it has one again.
    let mut waiting = false;
    while !worker.stopping() {
        let began = Instant::now();
        // Speech goes out only while the game knows where the player is, and only while fresh.
        let packet = outgoing.try_recv().ok().and_then(|(captured, packet)| {
            let fresh = began.saturating_duration_since(captured) < STALE
                && worker.voice.fresh_scene(began).is_some();
            fresh.then_some(packet)
        });
        let answer = client.exchange(packet.as_ref());
        if worker.stopping() {
            return;
        }
        match answer {
            Ok(received) => {
                if waiting {
                    waiting = false;
                    worker.say(connected.clone());
                }
                let at = Instant::now();
                for received in received {
                    // Playback is behind: the rest of this reply would play too late.
                    if incoming.try_send(Arrival { at, received }).is_err() {
                        break;
                    }
                }
            }
            Err(VoiceError::Position) => {
                if !waiting {
                    waiting = true;
                    worker.say("Voice is waiting for your position in the world.".to_owned());
                }
            }
            Err(error) => {
                worker.say(format!("Voice disconnected: {error}."));
                return;
            }
        }
        if let Some(rest) = TICK.checked_sub(began.elapsed()) {
            thread::sleep(rest);
        }
    }
}
