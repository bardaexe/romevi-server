// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Carries what the rules decided out: orders to the games' push streams, events to the
//! resources, the games' world sent again.
use crate::app::Hub;
use crate::world::decisions::{Decisions, Outgoing};
use romevi_session::packet::ToClient;

impl Hub {
    /// Run a rule that decides or refuses under the world's lock, then carry out what it
    /// decided.
    pub(crate) fn decide<E>(
        &self,
        rule: impl FnOnce(&mut crate::app::Lobby) -> Result<Decisions, E>,
    ) -> Result<(), E> {
        let decisions = self.world(rule)?;
        self.dispatch(decisions);
        Ok(())
    }

    /// Run a rule that decides a value (an entity it made, a group it added) or refuses under
    /// the world's lock, then carry out what it decided.
    pub(crate) fn decide_returning<T, E>(
        &self,
        rule: impl FnOnce(&mut crate::app::Lobby) -> Result<(T, Decisions), E>,
    ) -> Result<T, E> {
        let (value, decisions) = self.world(rule)?;
        self.dispatch(decisions);
        Ok(value)
    }

    /// Carry out what was decided: each order on its player's push stream, the orders for every
    /// game on each push stream, the events to the resources, then the games sent their world
    /// again. Called with the world's lock let go.
    pub(crate) fn dispatch(&self, decisions: Decisions) {
        let Decisions {
            orders,
            everyone,
            resources,
            worlds,
        } = decisions;
        if !orders.is_empty()
            && let Ok(streams) = self.streams.lock()
        {
            for (id, order) in orders {
                let packet = ToClient::Order(order).encode();
                if let (Some((_, stream)), Ok(packet)) = (streams.get(&id), packet) {
                    let _ = stream.send(Outgoing::Packets(packet));
                }
            }
        }
        if !everyone.is_empty()
            && let Ok(streams) = self.streams.lock()
        {
            for order in everyone {
                let Ok(packet) = ToClient::Order(order).encode() else {
                    continue;
                };
                for (_, stream) in streams.values() {
                    let _ = stream.send(Outgoing::Packets(packet.clone()));
                }
            }
        }
        if let Some(service) = self.resources.get()
            && !service.events(resources)
        {
            warn!(
                "server",
                "the resources' queue is full; a server event was dropped"
            );
        }
        if !worlds.is_empty()
            && let Ok(streams) = self.streams.lock()
        {
            for player in worlds {
                if let Some((_, stream)) = streams.get(&player) {
                    let _ = stream.send(Outgoing::World);
                }
            }
        }
    }
}
