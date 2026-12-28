// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The socket: sending from whatever thread, receiving and finding whose each packet is, what
//! waits for room, and rebinding.

use std::{
    io,
    net::{IpAddr, SocketAddr},
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use bytes::BytesMut;
use quinn_proto::{ConnectionEvent, DatagramEvent, EcnCodepoint, Transmit};

use crate::config::Direct;
use crate::link::{Link, Packet, Received};
use crate::stun;

use super::address;
use super::state::{Routing, Shared, Slot};
use super::{BESIDE_KEPT, BESIDE_LARGEST, BLOCKED_RETRY, LINK, RECEIVE_BATCH, RECEIVE_PASSES};

/// A connection a packet was for, with the packet; none for one that just came in.
pub(super) type Found = (Arc<Slot>, Option<ConnectionEvent>);

/// What the socket's thread keeps from pass to pass.
#[derive(Default)]
pub(super) struct Reading {
    received: Vec<Received>,
    found: Vec<Found>,
    /// The last pass stopped reading before the socket was empty (or failed): read again after
    /// this long.
    unread: Option<Duration>,
}

impl Shared {
    pub(super) fn rebind(&self) -> io::Result<()> {
        self.rebind_due.store(false, Ordering::Release);
        self.link.rebind(&self.registry, LINK)?;
        // Anything held for the old socket goes out on the new one.
        for slot in self.slots() {
            if let Some(entry) = slot.entry.lock().as_mut() {
                entry.conn.local_address_changed();
            }
            self.want(&slot);
        }
        Ok(())
    }

    /// How long the socket's thread may sleep.
    pub(super) fn timeout(&self, reading: &Reading, now: Instant) -> Option<Duration> {
        if !self.own.waiting.lock().is_empty() {
            return Some(Duration::ZERO);
        }
        let blocked = !self.blocked.lock().is_empty();
        [
            self.own.deadline(),
            self.link.next_delivery(),
            reading.unread.map(|after| now + after),
            blocked.then(|| now + BLOCKED_RETRY),
        ]
        .into_iter()
        .flatten()
        .min()
        .map(|at| at.saturating_duration_since(now))
    }

    /// Sends a packet; the error is that the socket has no room now. A packet lost any other
    /// way is one QUIC sends again.
    pub(super) fn send(&self, packet: &Packet<'_>) -> io::Result<()> {
        match self.link.send(packet) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Err(error),
            Err(error) => {
                // A client whose network changed moves to a new socket so its connections
                // migrate.
                let changed = matches!(
                    error.kind(),
                    io::ErrorKind::NetworkUnreachable
                        | io::ErrorKind::HostUnreachable
                        | io::ErrorKind::NetworkDown
                        | io::ErrorKind::AddrNotAvailable
                );
                if !self.server && changed {
                    self.rebind_due.store(true, Ordering::Release);
                }
                Ok(())
            }
        }
    }

    /// Sends what a connection made (`data`); `verified` when its handshake finished (a
    /// relay's limits trust those). False when the socket has no room.
    pub(super) fn send_transmit(&self, transmit: &Transmit, data: &[u8], verified: bool) -> bool {
        #[cfg(feature = "server")]
        if self.tunnel_out(transmit, data, verified) {
            return true;
        }
        #[cfg(not(feature = "server"))]
        let _ = verified;
        self.send(&packet(transmit, data)).is_ok()
    }

    /// Hears of writability only while a send waits for room. Should the registration fail,
    /// the waiting are still tried again every [`BLOCKED_RETRY`].
    pub(super) fn watch_writable(&self) {
        let wanted = !self.blocked.lock().is_empty();
        let _ = self.link.watch_writable(&self.registry, LINK, wanted);
    }

    /// Everyone who waited for room on the socket is served: it may have some again.
    pub(super) fn retry_blocked(&self) {
        let blocked = std::mem::take(&mut *self.blocked.lock());
        for slot in blocked {
            self.want_here(&slot);
        }
    }

    /// Reads a few batches and puts each packet into its connection's inbox; if the socket may
    /// hold more, the next pass comes at once (timers and sends are not starved by a flood).
    /// After a receive error it comes soon, since the socket's readiness may not be armed again.
    pub(super) fn receive(&self, reading: &mut Reading) {
        reading.unread = Some(Duration::ZERO);
        for _ in 0..RECEIVE_PASSES {
            reading.received.clear();
            let result = self.link.recv(&mut reading.received, RECEIVE_BATCH);
            let now = Instant::now();
            let count = reading.received.len() as u64;
            self.heard.fetch_add(count, Ordering::Relaxed);
            if !reading.received.is_empty() {
                let mut routing = self.routing.lock();
                for datagram in reading.received.drain(..) {
                    routing.datagram(&*self.link, now, datagram, &mut reading.found);
                }
                let beside = !routing.beside.is_empty() || routing.heard_pong();
                drop(routing);
                if beside {
                    self.beside_ready.notify_all();
                }
            }
            for (slot, packet) in reading.found.drain(..) {
                if let Some(packet) = packet {
                    slot.post(now, packet);
                }
                self.want_here(&slot);
            }
            match result {
                Ok(true) => {
                    reading.unread = None;
                    return;
                }
                Ok(false) => {}
                Err(_) => {
                    reading.unread = Some(BLOCKED_RETRY);
                    return;
                }
            }
        }
    }
}

/// `transmit`, whose bytes are `data`, for the socket.
fn packet<'a>(transmit: &Transmit, data: &'a [u8]) -> Packet<'a> {
    Packet {
        destination: transmit.destination,
        source: transmit.src_ip,
        ecn: transmit.ecn.map(|ecn| ecn as u8),
        contents: data,
        segment_size: transmit.segment_size,
    }
}

impl Routing {
    /// One datagram in, in this order: a relay's frame is opened; another datagram beside QUIC
    /// is kept for reading; a QUIC datagram from an address routed through a relay is dropped
    /// (it never arrives directly, so nobody can cut a player off by spoofing it); a source
    /// [`Direct`] keeps out is dropped; the rest is QUIC's.
    fn datagram(
        &mut self,
        link: &dyn Link,
        now: Instant,
        datagram: Received,
        found: &mut Vec<Found>,
    ) {
        #[cfg(feature = "server")]
        let Some(datagram) = self.tunnel_in(link, now, datagram, found) else {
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
        let from = (datagram.source, datagram.destination, datagram.ecn);
        self.quic(link, now, from, datagram.data, found);
    }

    /// Whether `source` may reach this endpoint directly ([`Direct`]).
    fn admits_direct(&self, source: &SocketAddr) -> bool {
        self.config.limits.direct == Direct::All
            || address::is_local(source.ip())
            || self.direct_peers.contains(source)
    }

    /// A QUIC datagram from `source` (a player's own address, also one a relay vouched for),
    /// which came to `destination`: the connection it is for goes into `found` with it.
    pub(super) fn quic(
        &mut self,
        link: &dyn Link,
        now: Instant,
        (source, destination, ecn): (SocketAddr, Option<IpAddr>, Option<u8>),
        data: BytesMut,
        found: &mut Vec<Found>,
    ) {
        let mut answer = std::mem::take(&mut self.answer);
        answer.clear();
        let ecn = ecn.and_then(EcnCodepoint::from_bits);
        let event = self
            .endpoint
            .handle(now, source, destination, ecn, data, &mut answer);
        match event {
            Some(DatagramEvent::ConnectionEvent(handle, event)) => {
                if let Some(routed) = self.connections.get(&handle.0) {
                    found.push((Arc::clone(&routed.slot), Some(event)));
                }
            }
            Some(DatagramEvent::NewConnection(incoming)) => {
                let came = self.incoming(link, now, incoming, &mut answer);
                found.extend(came.map(|slot| (slot, None)));
            }
            Some(DatagramEvent::Response(transmit)) => self.respond(link, &transmit, &answer),
            None => {}
        }
        self.answer = answer;
    }

    /// Sends what the endpoint itself answers (a Retry, a refusal, a reset). One the socket has
    /// no room for is lost, and the peer asks again.
    pub(super) fn respond(&mut self, link: &dyn Link, transmit: &Transmit, answer: &[u8]) {
        let data = &answer[..transmit.size];
        #[cfg(feature = "server")]
        if self.tunnel_out(link, transmit, data, false) {
            return;
        }
        let _ = link.send(&packet(transmit, data));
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
    }

    /// Whether a pong of a relay came and was not read yet.
    fn heard_pong(&self) -> bool {
        #[cfg(feature = "server")]
        return self.tunnels.has_pong();
        #[cfg(not(feature = "server"))]
        false
    }
}
