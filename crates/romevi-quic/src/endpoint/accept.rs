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

    /// Gives an accepted connection its first handle.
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
        Some(Connection(owner))
    }
}

impl State {
    pub(super) fn incoming(&mut self, now: Instant, incoming: Incoming) {
        let limits = self.config.limits.clone();
        let ip = incoming.remote_address().ip().to_canonical();
        let loopback = ip.is_loopback();
        let ip = address::counted(ip);
        if !self.server || self.closing || self.entries.len() >= limits.max_connections {
            return self.refuse(incoming);
        }
        if !incoming.remote_address_validated()
            && incoming.may_retry()
            && (!loopback || limits.retry_loopback)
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
        let counted_ip = if loopback && limits.exempt_loopback {
            None
        } else if self.admit(ip, now) {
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

    /// Whether `ip` (as [`address::counted`] has it) may start one more connection at `now`
    /// under the limits per address; if so it is counted.
    fn admit(&mut self, ip: IpAddr, now: Instant) -> bool {
        let limits = &self.config.limits;
        let allowance = Allowance {
            connections: limits.connections_per_ip,
            handshakes: limits.handshakes_per_ip,
            window: limits.handshake_window,
        };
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
