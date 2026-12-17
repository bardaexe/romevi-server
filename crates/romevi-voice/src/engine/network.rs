// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The network worker: every 40 ms it sends the freshest captured packet, if any, and takes the
//! frames the server handed on since.
use std::{
    sync::mpsc::{Receiver, SyncSender},
    thread,
    time::Instant,
};

use super::{STALE, TICK, Worker, mixer::Arrival};
use crate::{
    client::{Client, Transport},
    packet::Packet,
};

pub(super) fn exchange<T: Transport>(
    worker: &Worker,
    mut client: Client<T>,
    outgoing: &Receiver<(Instant, Packet)>,
    incoming: &SyncSender<Arrival>,
) {
    while !worker.stopping() {
        let began = Instant::now();
        // Speech goes out only while the game knows where the player is, and only while fresh.
        let packet = outgoing.try_recv().ok().and_then(|(captured, packet)| {
            let fresh = began.saturating_duration_since(captured) < STALE
                && worker.voice.fresh_scene(began).is_some();
            fresh.then_some(packet)
        });
        let sent = packet.as_ref().map_or(Ok(()), |packet| client.send(packet));
        let received = sent.and_then(|()| client.take());
        if worker.stopping() {
            return;
        }
        match received {
            Ok(received) => {
                let at = Instant::now();
                for received in received {
                    // Playback is behind: the rest would play too late.
                    if incoming.try_send(Arrival { at, received }).is_err() {
                        break;
                    }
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
