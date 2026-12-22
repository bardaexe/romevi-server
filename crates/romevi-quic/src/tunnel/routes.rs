// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's routes: which relay each player address was last heard through. The time is an
//! argument.

use std::{
    collections::HashMap,
    net::SocketAddr,
    time::{Duration, Instant},
};

/// A route ends after this long without a frame for it (QUIC's idle timeout is far shorter).
pub const ROUTE_LIFETIME: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug)]
struct Route {
    relay: SocketAddr,
    heard: Instant,
}

/// Player address to relay, each with when it was last heard.
#[derive(Debug)]
pub(crate) struct Routes {
    routes: HashMap<SocketAddr, Route>,
    capacity: usize,
}

impl Routes {
    /// Room for `capacity` routes at most.
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            routes: HashMap::new(),
            capacity,
        }
    }

    /// A frame for `player` came through `relay`: the route is made or renewed. False when the
    /// table is full even after the routes that ended are gone.
    pub(crate) fn heard(&mut self, player: SocketAddr, relay: SocketAddr, now: Instant) -> bool {
        if !self.routes.contains_key(&player) && self.routes.len() >= self.capacity {
            self.sweep(now);
            if self.routes.len() >= self.capacity {
                return false;
            }
        }
        self.routes.insert(player, Route { relay, heard: now });
        true
    }

    /// The relay `player` is routed through, if its route still lives at `now`.
    pub(crate) fn relay(&self, player: &SocketAddr, now: Instant) -> Option<SocketAddr> {
        self.routes
            .get(player)
            .filter(|route| now.saturating_duration_since(route.heard) < ROUTE_LIFETIME)
            .map(|route| route.relay)
    }

    /// The relay `player` was last routed through, whether or not its route ended: what QUIC
    /// sends there must never leave directly.
    pub(crate) fn last_relay(&self, player: &SocketAddr) -> Option<SocketAddr> {
        self.routes.get(player).map(|route| route.relay)
    }

    /// Forgets the routes that ended.
    pub(crate) fn sweep(&mut self, now: Instant) {
        self.routes
            .retain(|_, route| now.saturating_duration_since(route.heard) < ROUTE_LIFETIME);
    }

    /// Forgets every route through `relay` (its tunnel closed).
    pub(crate) fn forget_relay(&mut self, relay: SocketAddr) {
        self.routes.retain(|_, route| route.relay != relay);
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.routes.len()
    }
}
