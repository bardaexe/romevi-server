// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Connections coming in: admitting them, refusing them, and the limits per address.

use std::{
    net::IpAddr,
    sync::{Arc, Mutex},
    time::Instant,
};

use quinn_proto::{ConnectionHandle, Incoming};

use crate::{
    Limits,
    connection::{Connection, Handle},
    trust::Seen,
};

use super::per_ip::Allowance;
use super::state::{Entry, Slot, State};
use super::{Endpoint, address, lock};

impl Endpoint {
    pub(super) fn insert(
        &self,
        state: &mut State,
        handle: ConnectionHandle,
        conn: quinn_proto::Connection,
        seen: Option<Arc<Mutex<Seen>>>,
        counted_ip: Option<IpAddr>,
    ) -> Connection {
        let slot = Slot::new(handle.0);
        let owner = Arc::new(Handle {
            endpoint: self.clone(),
            slot: slot.clone(),
        });
        state
            .entries
            .insert(handle.0, Entry::new(conn, slot, seen, counted_ip));
        state.entries.get_mut(&handle.0).expect("inserted").handle = Arc::downgrade(&owner);
        Connection(owner)
    }

    /// The connection of `slot` stops counting toward its address's limit of connections open
    /// at once: the application knows who it is now. Its handshake stays counted in its window.
    /// Once is enough; nothing for a connection that is not counted (a client's, loopback's)
    /// or that ended.
    pub(crate) fn vouch(&self, slot: &Arc<Slot>) {
        let mut state = lock(&self.shared().state);
        let counted = state
            .entry(slot)
            .ok()
            .and_then(|entry| entry.counted_ip.take());
        if let Some(ip) = counted {
            state.forget_ip(ip);
        }
    }

    /// Gives an accepted connection its first handle. Datagrams found too early are looked for
    /// again now: QUIC tells of new ones only while none wait.
    pub(super) fn adopt(&self, state: &mut State, handle: usize) -> Option<Connection> {
        let entry = state.entries.get_mut(&handle)?;
        if let Some(owner) = entry.handle.upgrade() {
            return Some(Connection(owner));
        }
        let owner = Arc::new(Handle {
            endpoint: self.clone(),
            slot: entry.slot.clone(),
        });
        entry.handle = Arc::downgrade(&owner);
        if std::mem::take(&mut entry.early_datagrams) {
            entry.queued_datagrams = true;
            state.datagrams.push_back(handle);
            self.shared().datagram_ready.notify_all();
        }
        Some(Connection(owner))
    }
}

impl State {
    pub(super) fn incoming(&mut self, now: Instant, incoming: Incoming) {
        let limits = &self.config.limits;
        let (max_connections, retry_loopback) = (limits.max_connections, limits.retry_loopback);
        let exempt_loopback = limits.exempt_loopback;
        let source = incoming.remote_address().ip().to_canonical();
        let loopback = source.is_loopback();
        let ip = address::counted(source);
        if !self.server || self.closing || self.entries.len() >= max_connections {
            return self.refuse(incoming);
        }
        if !incoming.remote_address_validated()
            && incoming.may_retry()
            && (!loopback || retry_loopback)
        {
            let mut buffer = std::mem::take(&mut self.transmit);
            buffer.clear();
            match self.endpoint.retry(incoming, &mut buffer) {
                Ok(transmit) => {
                    self.transmit = buffer;
                    self.send_transmit(&transmit, false);
                }
                Err(error) => {
                    self.transmit = buffer;
                    self.endpoint.ignore(error.into_incoming());
                }
            }
            return;
        }
        let counted_ip = if loopback && exempt_loopback {
            None
        } else if self.admit(source, ip, now) {
            Some(ip)
        } else {
            self.refused_per_ip += 1;
            return self.refuse(incoming);
        };
        let mut buffer = std::mem::take(&mut self.transmit);
        buffer.clear();
        match self.endpoint.accept(incoming, now, &mut buffer, None) {
            Ok((handle, conn)) => {
                self.transmit = buffer;
                let slot = Slot::new(handle.0);
                self.entries
                    .insert(handle.0, Entry::new(conn, slot, None, counted_ip));
                self.mark(handle.0);
            }
            Err(error) => {
                self.transmit = buffer;
                if let Some(ip) = counted_ip {
                    self.forget_ip(ip);
                }
                if let Some(transmit) = error.response {
                    self.send_transmit(&transmit, false);
                }
            }
        }
    }

    /// Whether `source` may start one more connection at `now` under the limits per address,
    /// counted under `ip` (as [`address::counted`] has it); if so it is counted.
    fn admit(&mut self, source: IpAddr, ip: IpAddr, now: Instant) -> bool {
        let allowance = allowance(&self.config.limits, source);
        self.per_ip.entry(ip).or_default().admit(allowance, now)
    }

    pub(super) fn refuse(&mut self, incoming: Incoming) {
        let mut buffer = std::mem::take(&mut self.transmit);
        buffer.clear();
        let transmit = self.endpoint.refuse(incoming, &mut buffer);
        self.transmit = buffer;
        self.send_transmit(&transmit, false);
    }

    pub(super) fn forget_ip(&mut self, ip: IpAddr) {
        if let Some(per_ip) = self.per_ip.get_mut(&ip) {
            per_ip.connections = per_ip.connections.saturating_sub(1);
            if per_ip.connections == 0 && per_ip.handshakes.is_empty() {
                self.per_ip.remove(&ip);
            }
        }
    }

    pub(super) fn expire(&mut self, now: Instant) {
        while let Some(&(at, handle)) = self.timers.first() {
            if at > now {
                break;
            }
            self.timers.pop_first();
            if let Some(entry) = self.entries.get_mut(&handle) {
                entry.timer = None;
                entry.conn.handle_timeout(now);
                self.mark(handle);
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
