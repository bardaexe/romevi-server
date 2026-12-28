// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The worker that reports a running server to a server list other than the portal's
//! (`crate::net::server_list` holds the reports themselves).
use std::{
    net::SocketAddr,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use crate::{
    Server,
    app::Hub,
    net::server_list::{Facts, Reports},
    update::ThisBuild,
};

/// How often the worker wakes to see whether a report is due or the server is gone.
const WAKE_EVERY: Duration = Duration::from_millis(250);

impl Server {
    /// Sends `reports` until this server is dropped or they are closed: one now, one `every`, and
    /// one when a relay in front changes. `port` is the one players use from outside.
    pub fn report_to_list(
        &self,
        reports: Arc<Reports>,
        port: u16,
        every: Duration,
    ) -> std::io::Result<()> {
        let weak = Arc::downgrade(&self.shared);
        thread::Builder::new()
            .name("romevi-server-list".into())
            .spawn(move || {
                let (mut next, mut relay_changes) = (Instant::now(), 0);
                while let Some(hub) = weak.upgrade() {
                    let changes = hub.owner_relays.changes();
                    if Instant::now() >= next || changes != relay_changes {
                        relay_changes = changes;
                        let facts = hub.facts_for_a_list(port, every);
                        // Not held while a slow list answers.
                        drop(hub);
                        if let Some(facts) = facts {
                            reports.report(&facts);
                        }
                        next = Instant::now() + every;
                    }
                    thread::sleep(WAKE_EVERY);
                }
            })?;
        Ok(())
    }
}

impl Hub {
    /// What another list is told now: what any launcher may ask this server, and where it is.
    fn facts_for_a_list(&self, port: u16, every: Duration) -> Option<Facts> {
        let relayed = self.owner_relays.on();
        // Behind relays the server's own address is told to nobody.
        let address = match relayed {
            true => self.owner_relays.primary(),
            false => self.reach.seen_outside(port),
        };
        Some(Facts {
            info: self.public_info().ok()?,
            key: self.server_key.to_string(),
            build: ThisBuild::current().build,
            address,
            port,
            relayed,
            guard: crate::identity::auth::door::Door::asked(),
            every,
        })
    }
}

impl super::reach::Reachability {
    /// Where players reach the server from outside: the address STUN saw, with the port its router
    /// keeps for it, or `port` (forwarded, or its own) when the router keeps none.
    fn seen_outside(&self, port: u16) -> Option<SocketAddr> {
        let outside = (*self.outside.read().unwrap_or_else(|e| e.into_inner()))?;
        let kept = outside.steady.then(|| outside.address.port());
        Some(SocketAddr::new(outside.address.ip(), kept.unwrap_or(port)))
    }
}
