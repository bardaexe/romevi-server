// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The push streams: a player's stream opened, and what waits for each game handed to it.

use super::Host;
use crate::world::decisions::Outgoing;
use romevi_session::Order;
use romevi_session::packet::{self, ToClient};
use std::sync::mpsc;

impl Host {
    /// `source`'s push stream, opened on `connection`: what waits for that player goes to `to`
    /// now, and everything after as soon as it is ready. A newer stream replaces it.
    pub fn listen(&mut self, source: u64, connection: u64, to: mpsc::Sender<Outgoing>) {
        self.listeners.insert(source, (connection, to));
        // Its game is told the players' looks as its views show them.
        self.scope_forget(source);
        self.marks_for_new_stream(source);
        self.particles_for_new_stream(source);
        self.flush();
    }

    /// Hands every open push stream what waits for its player. A stream opened on another
    /// connection than the one that holds the seat now, or one that is gone, is dropped.
    pub fn flush(&mut self) {
        self.scope_queues();
        let open: Vec<(u64, u64, mpsc::Sender<Outgoing>)> = self
            .listeners
            .iter()
            .map(|(id, (connection, to))| (*id, *connection, to.clone()))
            .collect();
        for (id, opened, to) in open {
            let taken_back = self
                .connections
                .get(&id)
                .is_some_and(|connection| *connection != opened);
            if taken_back || !self.flush_to(id, &to) {
                self.listeners.remove(&id);
            }
        }
    }

    /// Sends what waits for player `id` to its stream `to`: the orders, then the packets.
    /// False when the stream is gone.
    pub(super) fn flush_to(&mut self, id: u64, to: &mpsc::Sender<Outgoing>) -> bool {
        let waiting: Vec<Order> = self
            .queues
            .get_mut(&id)
            .map(|queue| queue.drain(..).collect())
            .unwrap_or_default();
        let mut batch: Vec<u8> = Vec::new();
        for order in waiting {
            let Ok(packet) = ToClient::Order(order).encode() else {
                warn!(
                    "event",
                    "an order for player {id} is too large to send; it was dropped"
                );
                continue;
            };
            let full = !batch.is_empty() && batch.len() + 1 + packet.len() > packet::MAX_PACKET;
            if full
                && to
                    .send(Outgoing::Packets(std::mem::take(&mut batch)))
                    .is_err()
            {
                return false;
            }
            if !batch.is_empty() {
                batch.push(b'\n');
            }
            batch.extend_from_slice(&packet);
        }
        if !batch.is_empty() && to.send(Outgoing::Packets(batch)).is_err() {
            return false;
        }
        loop {
            let packets = self.pull(id);
            if packets.is_empty() {
                return true;
            }
            if to.send(Outgoing::Packets(packets)).is_err() {
                return false;
            }
        }
    }
}
