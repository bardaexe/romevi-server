// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The socket: sending, sending again what would block, receiving, rebinding, and the timers.

use std::{
    io,
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant},
};

use bytes::BytesMut;
use quinn_proto::{DatagramEvent, EcnCodepoint, Transmit};

use crate::config::Direct;
use crate::link::{Packet, Received};
use crate::stun;

use super::address;
use super::state::{Blocked, State};
use super::{BESIDE_KEPT, BESIDE_LARGEST, BLOCKED_RETRY, LINK, RECEIVE_BATCH, RECEIVE_PASSES};

impl State {
    pub(super) fn rebind(&mut self, now: Instant) -> io::Result<()> {
        self.last_rebind = Some(now);
        self.rebind_due = false;
        self.link.rebind(&self.registry, LINK)?;
        // Anything held for the old socket goes out on the new one.
        let handles: Vec<usize> = self.entries.keys().copied().collect();
        for handle in handles {
            if let Some(entry) = self.entries.get_mut(&handle) {
                entry.conn.local_address_changed();
            }
            self.mark(handle);
        }
        Ok(())
    }

    /// How long the I/O thread may sleep.
    pub(super) fn timeout(&self, now: Instant) -> Option<Duration> {
        let mut next = self.timers.first().map(|(at, _)| *at);
        if let Some(delivery) = self.link.next_delivery() {
            next = Some(next.map_or(delivery, |at| at.min(delivery)));
        }
        if !self.dirty.is_empty() {
            return Some(Duration::ZERO);
        }
        if let Some(after) = self.unread {
            next = Some(next.map_or(now + after, |at| at.min(now + after)));
        }
        if self.blocked.is_some() {
            let soon = now + BLOCKED_RETRY;
            next = Some(next.map_or(soon, |at| at.min(soon)));
        }
        next.map(|at| at.saturating_duration_since(now))
    }

    pub(super) fn send(&mut self, packet: &Packet<'_>) -> io::Result<()> {
        match self.link.send(packet) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Err(error),
            Err(error) => {
                // A lost packet; QUIC sends it again. A client whose network changed moves to a
                // new socket so its connections migrate.
                if !self.server
                    && matches!(
                        error.kind(),
                        io::ErrorKind::NetworkUnreachable
                            | io::ErrorKind::HostUnreachable
                            | io::ErrorKind::NetworkDown
                            | io::ErrorKind::AddrNotAvailable
                    )
                {
                    self.rebind_due = true;
                }
                Ok(())
            }
        }
    }

    /// Sends what QUIC made; `verified` when it belongs to a connection whose handshake
    /// finished (a relay's limits trust those). False when the socket is full.
    #[cfg_attr(not(feature = "server"), allow(unused_variables))]
    pub(super) fn send_transmit(&mut self, transmit: &Transmit, verified: bool) -> bool {
        if self.blocked.is_some() {
            // The socket is full; this packet is lost and QUIC recovers it.
            return false;
        }
        #[cfg(feature = "server")]
        if self.tunnel_out(transmit, verified) {
            return true;
        }
        let data = std::mem::take(&mut self.transmit);
        let packet = Packet {
            destination: transmit.destination,
            source: transmit.src_ip,
            ecn: transmit.ecn.map(|ecn| ecn as u8),
            contents: &data[..transmit.size],
            segment_size: transmit.segment_size,
        };
        let sent = match self.send(&packet) {
            Ok(()) => true,
            Err(_) => {
                self.blocked = Some(Blocked {
                    data: data[..transmit.size].to_vec(),
                    destination: transmit.destination,
                    source: transmit.src_ip,
                    ecn: packet.ecn,
                    segment_size: transmit.segment_size,
                });
                false
            }
        };
        self.transmit = data;
        sent
    }

    /// Hear of writability only while a send waits for room. Should the registration fail,
    /// the blocked send is still tried again every [`BLOCKED_RETRY`].
    pub(super) fn watch_writable(&mut self) {
        let wanted = self.blocked.is_some();
        let _ = self.link.watch_writable(&self.registry, LINK, wanted);
    }

    pub(super) fn retry_blocked(&mut self) {
        let Some(blocked) = self.blocked.take() else {
            return;
        };
        let packet = Packet {
            destination: blocked.destination,
            source: blocked.source,
            ecn: blocked.ecn,
            contents: &blocked.data,
            segment_size: blocked.segment_size,
        };
        if self.send(&packet).is_err() {
            self.blocked = Some(blocked);
            return;
        }
        for handle in std::mem::take(&mut self.starved) {
            self.mark(handle);
        }
    }

    /// Reads a few batches; if the socket may hold more, the next pass comes at once (timers
    /// and sends are not starved by a flood). After a receive error it comes soon, since the
    /// socket's readiness may not be armed again.
    pub(super) fn receive(&mut self, now: Instant) {
        let mut received = std::mem::take(&mut self.received);
        self.unread = None;
        for _ in 0..RECEIVE_PASSES {
            received.clear();
            let result = self.link.recv(&mut received, RECEIVE_BATCH);
            for datagram in received.drain(..) {
                self.datagram(now, datagram);
            }
            match result {
                Ok(true) => {
                    self.received = received;
                    return;
                }
                Ok(false) => {}
                Err(_) => {
                    self.unread = Some(BLOCKED_RETRY);
                    self.received = received;
                    return;
                }
            }
        }
        self.unread = Some(Duration::ZERO);
        self.received = received;
    }

    /// One datagram in, in this order: a relay's frame is opened; another datagram beside QUIC
    /// is kept for reading; a QUIC datagram from an address routed through a relay is dropped
    /// (it never arrives directly, so nobody can cut a player off by spoofing it); a source
    /// [`Direct`] keeps out is dropped; the rest is QUIC's.
    pub(super) fn datagram(&mut self, now: Instant, datagram: Received) {
        #[cfg(feature = "server")]
        let Some(datagram) = self.tunnel_in(now, datagram) else {
            return;
        };
        let direct = self.admits_direct(&datagram.source);
        if stun::is_beside_quic(&datagram.data) {
            if direct {
                self.beside(datagram);
            } else {
                self.strangers_dropped += 1;
            }
            return;
        }
        #[cfg(feature = "server")]
        if self.routed(&datagram.source, now) {
            self.tunnels.counts.routed_dropped += 1;
            return;
        }
        if !direct {
            self.strangers_dropped += 1;
            return;
        }
        let ecn = datagram.ecn;
        self.quic(
            now,
            datagram.source,
            datagram.destination,
            ecn,
            datagram.data,
        );
    }

    /// Whether `source` may reach this endpoint directly ([`Direct`]).
    fn admits_direct(&self, source: &SocketAddr) -> bool {
        self.config.limits.direct == Direct::All
            || address::is_local(source.ip())
            || self.direct_peers.contains(source)
    }

    /// A QUIC datagram from `source` (a player's own address, also one a relay vouched for).
    pub(super) fn quic(
        &mut self,
        now: Instant,
        source: SocketAddr,
        destination: Option<IpAddr>,
        ecn: Option<u8>,
        data: BytesMut,
    ) {
        let mut buffer = std::mem::take(&mut self.transmit);
        buffer.clear();
        let event = self.endpoint.handle(
            now,
            source,
            destination,
            ecn.and_then(EcnCodepoint::from_bits),
            data,
            &mut buffer,
        );
        self.transmit = buffer;
        match event {
            Some(DatagramEvent::ConnectionEvent(handle, event)) => {
                if let Some(entry) = self.entries.get_mut(&handle.0) {
                    entry.conn.handle_event(event);
                    #[cfg(feature = "server")]
                    self.to_lane(handle.0, now);
                    self.mark(handle.0);
                }
            }
            Some(DatagramEvent::NewConnection(incoming)) => self.incoming(now, incoming),
            Some(DatagramEvent::Response(transmit)) => {
                self.send_transmit(&transmit, false);
            }
            None => {}
        }
    }

    /// A datagram beside QUIC: a knock only had to pass the router and is dropped; anything
    /// else small is kept for [`super::Endpoint::recv_beside`].
    fn beside(&mut self, datagram: Received) {
        if stun::is_knock(&datagram.data) || datagram.data.len() > BESIDE_LARGEST {
            return;
        }
        if self.beside.len() >= BESIDE_KEPT {
            self.beside.pop_front();
        }
        self.beside
            .push_back((datagram.source, datagram.data.to_vec()));
        self.notify_beside = true;
    }
}
