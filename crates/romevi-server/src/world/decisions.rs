// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the rules decide, for the server to carry out.
use romevi_session::{Order, PlayerId, resource::Event};

/// What a rule decided, carried out in this order (`crate::app::dispatch`): orders to games,
/// orders to every game with a push stream, events to resources, games sent their world again.
#[derive(Default)]
pub(crate) struct Decisions {
    /// Orders to one game each, on its push stream.
    pub(crate) orders: Vec<(PlayerId, Order)>,
    /// Orders to every game that has a push stream.
    pub(crate) everyone: Vec<Order>,
    /// Events for the resources, each with its source (a player's id; 0 for the server).
    pub(crate) resources: Vec<(u64, Event)>,
    /// Games whose push streams send `romevi:world` again now (their bucket or its settings
    /// changed).
    pub(crate) worlds: Vec<PlayerId>,
}

impl Decisions {
    /// Add `other`'s decisions after these.
    pub(crate) fn extend(&mut self, other: Decisions) {
        let Decisions {
            orders,
            everyone,
            resources,
            worlds,
        } = other;
        self.orders.extend(orders);
        self.everyone.extend(everyone);
        self.resources.extend(resources);
        self.worlds.extend(worlds);
    }

    /// `order` to the games of `to`, once each.
    pub(crate) fn order(&mut self, to: impl IntoIterator<Item = PlayerId>, order: &Order) {
        for id in to {
            if !self
                .orders
                .iter()
                .any(|(other, given)| *other == id && given == order)
            {
                self.orders.push((id, order.clone()));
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
