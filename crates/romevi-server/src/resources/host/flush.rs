// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The push streams: a player's stream opened, and what waits for each game handed to it.

use super::{EVENTS, Host};
use crate::world::decisions::Outgoing;
use romevi_session::{FRAME_LIMIT, Order, push};
use std::sync::mpsc;

impl Host {
    /// `source`'s push stream, opened on `connection`: what waits for that player goes to `to`
    /// now, and everything after as soon as it is ready. A newer stream replaces it.
    pub fn listen(&mut self, source: u64, connection: u64, to: mpsc::Sender<Outgoing>) {
        self.listeners.insert(source, (connection, to));
        self.flush();
    }

    /// Hands every open push stream what waits for its player. A stream opened on another
    /// connection than the one that holds the seat now, or one that is gone, is dropped.
    pub fn flush(&mut self) {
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
        let mut batch: Vec<String> = Vec::new();
        let mut size = EVENTS.len();
        for order in waiting {
            let Ok(token) = order.to_event().and_then(|event| event.token()) else {
                continue;
            };
            if EVENTS.len() + 1 + token.len() > FRAME_LIMIT {
                warn!(
                    "event",
                    "an order for player {id} is too large to send; it was dropped"
                );
                continue;
            }
            if !batch.is_empty()
                && (size + 1 + token.len() > FRAME_LIMIT || batch.len() >= push::MAX_EVENTS)
            {
                if to
                    .send(Outgoing::Events(std::mem::take(&mut batch)))
                    .is_err()
                {
                    return false;
                }
                size = EVENTS.len();
            }
            size += 1 + token.len();
            batch.push(token);
        }
        if !batch.is_empty() && to.send(Outgoing::Events(batch)).is_err() {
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
