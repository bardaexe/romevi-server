// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Carries what the rules decided out: orders to the games' push streams, events to the
//! resources.
use crate::app::Hub;
use crate::world::decisions::{Decisions, Outgoing};

impl Hub {
    /// Send what was decided: each order on its player's push stream, the events to the
    /// resources.
    pub(crate) fn send(&self, decisions: Decisions) {
        if let Ok(streams) = self.streams.lock() {
            for (id, event) in decisions.orders {
                if let (Some((_, stream)), Ok(token)) = (streams.get(&id), event.token()) {
                    let _ = stream.send(Outgoing::Events(vec![token]));
                }
            }
        }
        if let Some(service) = self.resources.get()
            && !service.events(decisions.resources)
        {
            warn!(
                "server",
                "the resources' queue is full; a server event was dropped"
            );
        }
    }
}
