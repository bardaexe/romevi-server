// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Connections coming in: admitting them, refusing them, and the limits per address.

use std::{
    net::IpAddr,
    sync::{Arc, Mutex},
    time::Instant,
};

use quinn_proto::{ConnectionHandle, Incoming};

use crate::{Limits, connection::Connection, link::Link, trust::Seen};

use super::per_ip::Allowance;
use super::state::{Routed, Routing, Slot};
use super::{Endpoint, address};

impl Endpoint {
    /// The first handle of a connection this endpoint dialled.
    pub(super) fn dialled(
        &self,
        routing: &mut Routing,
        (handle, conn): (ConnectionHandle, quinn_proto::Connection),
        seen: Arc<Mutex<Seen>>,
    ) -> Connection {
        let slot = Slot::new(handle.0, conn, Some(seen), 0);
        let routed = Routed {
            slot: Arc::clone(&slot),
            counted_ip: None,
        };
        routing.connections.insert(handle.0, routed);
        slot.adopt(self)
    }

    /// The connection of `slot` stops counting toward its address's limit of connections open
    /// at once: the application knows who it is now. Its handshake stays counted in its window.
    /// Once is enough; nothing for a connection that is not counted (a client's, loopback's)
    /// or that ended.
    pub(crate) fn vouch(&self, slot: &Arc<Slot>) {
        let mut routing = self.shared().routing.lock();
        let counted = routing
            .connections
            .get_mut(&slot.handle)
            .filter(|routed| Arc::ptr_eq(&routed.slot, slot))
            .and_then(|routed| routed.counted_ip.take());
        if let Some(ip) = counted {
            routing.forget_ip(ip);
        }
    }
}

impl Routing {
    /// A connection comes in: refused, asked to prove its address (`answer` is room for that),
    /// or taken, and then it is to be served.
    pub(super) fn incoming(
        &mut self,
        link: &dyn Link,
        now: Instant,
        incoming: Incoming,
        answer: &mut Vec<u8>,
    ) -> Option<Arc<Slot>> {
        let limits = &self.config.limits;
        let (max_connections, retry_loopback) = (limits.max_connections, limits.retry_loopback);
        let exempt_loopback = limits.exempt_loopback;
        let source = incoming.remote_address().ip().to_canonical();
        let loopback = source.is_loopback();
        let ip = address::counted(source);
        answer.clear();
        if !self.server || self.closing || self.connections.len() >= max_connections {
            self.refuse(link, incoming, answer);
            return None;
        }
        if !incoming.remote_address_validated()
            && incoming.may_retry()
            && (!loopback || retry_loopback)
        {
            match self.endpoint.retry(incoming, answer) {
                Ok(transmit) => self.respond(link, &transmit, answer),
                Err(error) => self.endpoint.ignore(error.into_incoming()),
            }
            return None;
        }
        let counted_ip = if loopback && exempt_loopback {
            None
        } else if self.admit(source, ip, now) {
            Some(ip)
        } else {
            self.refused_per_ip += 1;
            self.refuse(link, incoming, answer);
            return None;
        };
        match self.endpoint.accept(incoming, now, answer, None) {
            Ok((handle, conn)) => {
                let slot = Slot::new(handle.0, conn, None, self.first_lane);
                let routed = Routed {
                    slot: Arc::clone(&slot),
                    counted_ip,
                };
                self.connections.insert(handle.0, routed);
                Some(slot)
            }
            Err(error) => {
                if let Some(ip) = counted_ip {
                    self.forget_ip(ip);
                }
                if let Some(transmit) = error.response {
                    self.respond(link, &transmit, answer);
                }
                None
            }
        }
    }

    /// Whether `source` may start one more connection at `now` under the limits per address,
    /// counted under `ip` (as [`address::counted`] has it); if so it is counted.
    fn admit(&mut self, source: IpAddr, ip: IpAddr, now: Instant) -> bool {
        let allowance = allowance(&self.config.limits, source);
        self.per_ip.entry(ip).or_default().admit(allowance, now)
    }

    fn refuse(&mut self, link: &dyn Link, incoming: Incoming, answer: &mut Vec<u8>) {
        let transmit = self.endpoint.refuse(incoming, answer);
        self.respond(link, &transmit, answer);
    }

    pub(super) fn forget_ip(&mut self, ip: IpAddr) {
        if let Some(per_ip) = self.per_ip.get_mut(&ip) {
            per_ip.connections = per_ip.connections.saturating_sub(1);
            if per_ip.connections == 0 && per_ip.handshakes.is_empty() {
                self.per_ip.remove(&ip);
            }
        }
    }
}

/// The limits `source` is held to: a shared address's ([`crate::Limits::shared`]) or the
/// limits per IP.
fn allowance(limits: &Limits, source: IpAddr) -> Allowance {
    let shared = limits.shared.iter().any(|network| network.contains(source));
    let (connections, handshakes) = if shared {
        (limits.shared_connections, limits.shared_handshakes)
    } else {
        (limits.connections_per_ip, limits.handshakes_per_ip)
    };
    Allowance {
        connections,
        handshakes,
        window: limits.handshake_window,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Network;

    #[test]
    fn a_listed_address_is_held_to_the_shared_limits() {
        let limits = Limits {
            shared: vec![Network::new("2001:db8:5::".parse().unwrap(), 48).unwrap()],
            shared_connections: 4160,
            shared_handshakes: 4100,
            ..Limits::default()
        };
        let listed = allowance(&limits, "2001:db8:5:1::7".parse().unwrap());
        assert_eq!((listed.connections, listed.handshakes), (4160, 4100));
        assert_eq!(listed.window, limits.handshake_window);
        let other = allowance(&limits, "2001:db8:6::7".parse().unwrap());
        let defaults = (limits.connections_per_ip, limits.handshakes_per_ip);
        assert_eq!((other.connections, other.handshakes), defaults);
    }
}
