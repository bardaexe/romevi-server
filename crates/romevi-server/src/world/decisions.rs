// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the rules decide for the players' games.
use romevi_session::{PlayerId, resource::Event};

/// What one fight decision sends: orders to games, events to resources.
#[derive(Default)]
pub(crate) struct Decisions {
    pub(crate) orders: Vec<(PlayerId, Event)>,
    pub(crate) resources: Vec<(u64, Event)>,
}

impl Decisions {
    pub(crate) fn order(&mut self, to: impl IntoIterator<Item = PlayerId>, event: &Event) {
        for id in to {
            if !self
                .orders
                .iter()
                .any(|(other, e)| *other == id && e == event)
            {
                self.orders.push((id, event.clone()));
            }
        }
    }
}

/// What a player's push stream sends next (`LISTEN`).
pub(crate) enum Outgoing {
    /// Event tokens, oldest first, as many as fit in one frame.
    Events(Vec<String>),
    /// Packets, one a line, at most `packet::MAX_PACKET` bytes.
    Packets(Vec<u8>),
    /// The player's world changed (their routing bucket, or its time, weather or population):
    /// the stream sends `romevi:world` again (`crate::world::buckets`).
    World,
}
