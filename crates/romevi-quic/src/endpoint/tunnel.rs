// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game server's side of its relays' tunnels: frames from a relay are opened and their
//! packets given to QUIC with the player's address as the source; what QUIC sends to a routed
//! address is wrapped and goes back through that relay. The frame itself is [`crate::tunnel`].

use std::{
    collections::{HashMap, VecDeque},
    io,
    net::SocketAddr,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use bytes::BytesMut;
use quinn_proto::Transmit;

use crate::{
    config::MAX_UDP_PAYLOAD,
    link::{Link, Packet, Received},
    trust::provider,
    tunnel::{self, Frame, Keys, Kind, OVERHEAD_V4, PING_ID_BYTES, Routes, TunnelCounts, Window},
};

use super::outer::Outer;
use super::socket::Found;
use super::state::{Routing, Shared, Slot};
use super::{Endpoint, deadline_passed};

/// Routes kept per connection the server allows: a player may come from a few addresses.
const ROUTES_PER_CONNECTION: usize = 4;
/// How often routes that ended are forgotten.
const SWEEP_EVERY: Duration = Duration::from_secs(1);
/// Pongs kept per relay until a ping reads them.
const PONGS_KEPT: usize = 8;

/// One relay's tunnel at the server.
pub(super) struct Peer {
    keys: Keys,
    /// The last counter sent (counters start at 1).
    sent: u64,
    window: Window,
    /// A development server takes loopback players through a relay on its own PC.
    loopback_players: bool,
    /// Ids of pongs not read yet.
    pongs: VecDeque<u64>,
}

/// Every tunnel of an endpoint, either side.
pub(super) struct Tunnels {
    pub(super) peers: HashMap<SocketAddr, Peer>,
    pub(super) routes: Routes,
    /// The relay's side: the server it forwards to.
    pub(super) outer: Option<Outer>,
    pub(super) counts: TunnelCounts,
    swept: Option<Instant>,
    /// Room for the frame being sealed.
    pub(super) sealed: Vec<u8>,
}

impl Tunnels {
    pub(super) fn new(max_connections: usize) -> Self {
        Self {
            peers: HashMap::new(),
            routes: Routes::new(max_connections.saturating_mul(ROUTES_PER_CONNECTION)),
            outer: None,
            counts: TunnelCounts::default(),
            swept: None,
            sealed: Vec::with_capacity(usize::from(MAX_UDP_PAYLOAD)),
        }
    }

    /// Whether a pong came and was not read yet.
    pub(super) fn has_pong(&self) -> bool {
        self.peers.values().any(|peer| !peer.pongs.is_empty())
    }
}

impl Shared {
    /// [`Routing::tunnel_out`] for a connection's packet. While no tunnel was ever opened the
    /// routing is not asked, so that lanes send without meeting there.
    pub(super) fn tunnel_out(&self, transmit: &Transmit, data: &[u8], verified: bool) -> bool {
        self.tunnelled.load(Ordering::Acquire)
            && self
                .routing
                .lock()
                .tunnel_out(&*self.link, transmit, data, verified)
    }
}

impl Routing {
    /// A datagram that may be a frame: opened and consumed if it comes from a relay's tunnel
    /// (or, on the relay's side, from the server); given back otherwise.
    pub(super) fn tunnel_in(
        &mut self,
        link: &dyn Link,
        now: Instant,
        datagram: Received,
        found: &mut Vec<Found>,
    ) -> Option<Received> {
        if datagram.data.first() != Some(&tunnel::MARK) {
            return Some(datagram);
        }
        if self.tunnels.peers.contains_key(&datagram.source) {
            self.peer_frame(link, now, datagram, found);
            return None;
        }
        if self.tunnels.outer.is_some() {
            self.outer_frame(link, datagram);
            return None;
        }
        Some(datagram)
    }

    /// A frame from a relay: a player's packet goes to QUIC from the player's address.
    fn peer_frame(
        &mut self,
        link: &dyn Link,
        now: Instant,
        datagram: Received,
        found: &mut Vec<Found>,
    ) {
        let relay = datagram.source;
        let mut data = datagram.data;
        let Some(peer) = self.tunnels.peers.get_mut(&relay) else {
            return;
        };
        let opened = match tunnel::open(&peer.keys.to_server, &mut data) {
            Ok(opened) if peer.window.take(opened.counter) => opened,
            _ => {
                self.tunnels.counts.frames_refused += 1;
                return;
            }
        };
        match (opened.kind, opened.player) {
            (Kind::Pong, _) => {
                if let Some(id) = data[opened.payload.clone()].first_chunk::<PING_ID_BYTES>() {
                    if peer.pongs.len() >= PONGS_KEPT {
                        peer.pongs.pop_front();
                    }
                    peer.pongs.push_back(u64::from_be_bytes(*id));
                }
            }
            (Kind::Packet, Some(player)) => {
                let loopback = peer.loopback_players;
                if !tunnel::admissible(player, loopback)
                    || !self.tunnels.routes.heard(player, relay, now)
                {
                    self.tunnels.counts.frames_refused += 1;
                    return;
                }
                data.truncate(opened.payload.end);
                let packet: BytesMut = data.split_off(opened.payload.start);
                let from = (player, datagram.destination, None);
                self.quic(link, now, from, packet, found);
            }
            _ => {}
        }
    }

    /// Whether `source` has a live route: its packets come only through its relay.
    pub(super) fn routed(&self, source: &SocketAddr, now: Instant) -> bool {
        self.tunnels.routes.relay(source, now).is_some()
    }

    /// Sends a transmit to a routed address through its relay, one frame per segment, and
    /// answers true; false when the destination is not routed. Never sends to a routed address
    /// directly. A frame that would not fit, or that a full socket refuses, is lost.
    pub(super) fn tunnel_out(
        &mut self,
        link: &dyn Link,
        transmit: &Transmit,
        data: &[u8],
        verified: bool,
    ) -> bool {
        let player = transmit.destination;
        let Some(relay) = self.tunnels.routes.last_relay(&player) else {
            return false;
        };
        let tunnels = &mut self.tunnels;
        let Some(peer) = tunnels.peers.get_mut(&relay) else {
            return true;
        };
        let largest = usize::from(MAX_UDP_PAYLOAD) - tunnel::overhead(&player);
        let segment = transmit.segment_size.unwrap_or(transmit.size).max(1);
        for inner in data.chunks(segment) {
            if inner.len() > largest {
                tunnels.counts.unsent += 1;
                continue;
            }
            peer.sent += 1;
            let frame = Frame {
                kind: Kind::Packet,
                verified,
                player: Some(player),
                payload: inner,
            };
            tunnel::seal(
                &peer.keys.to_players,
                peer.sent,
                &frame,
                &mut tunnels.sealed,
            );
            let packet = Packet {
                destination: relay,
                source: None,
                ecn: None,
                contents: &tunnels.sealed,
                segment_size: None,
            };
            if link.send(&packet).is_err() {
                tunnels.counts.unsent += 1;
            }
        }
        true
    }

    /// Forgets the routes that ended, at most once per [`SWEEP_EVERY`].
    pub(super) fn sweep_tunnels(&mut self, now: Instant) {
        if self
            .tunnels
            .swept
            .is_some_and(|at| now.saturating_duration_since(at) < SWEEP_EVERY)
        {
            return;
        }
        self.tunnels.swept = Some(now);
        self.tunnels.routes.sweep(now);
    }

    /// Seals and sends a ping to `relay` padded to `bytes`; false when there is no such tunnel.
    fn send_ping(&mut self, link: &dyn Link, relay: SocketAddr, id: u64, bytes: usize) -> bool {
        let Some(peer) = self.tunnels.peers.get_mut(&relay) else {
            return false;
        };
        let mut payload = vec![0u8; bytes.saturating_sub(OVERHEAD_V4).max(PING_ID_BYTES)];
        payload[..PING_ID_BYTES].copy_from_slice(&id.to_be_bytes());
        peer.sent += 1;
        let frame = Frame {
            kind: Kind::Ping,
            verified: false,
            player: None,
            payload: &payload,
        };
        tunnel::seal(
            &peer.keys.to_players,
            peer.sent,
            &frame,
            &mut self.tunnels.sealed,
        );
        let packet = Packet {
            destination: relay,
            source: None,
            ecn: None,
            contents: &self.tunnels.sealed,
            segment_size: None,
        };
        let _ = link.send(&packet);
        true
    }

    /// Takes the pong `id` of `relay` if it came; Err when the tunnel is gone.
    fn take_pong(&mut self, relay: SocketAddr, id: u64) -> io::Result<bool> {
        let peer = self.tunnels.peers.get_mut(&relay).ok_or_else(no_tunnel)?;
        let Some(at) = peer.pongs.iter().position(|pong| *pong == id) else {
            return Ok(false);
        };
        peer.pongs.remove(at);
        Ok(true)
    }
}

fn no_tunnel() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "no tunnel to that relay")
}

impl Endpoint {
    /// Opens the tunnel of a relay whose link sits at `relay` (server side): its frames are
    /// taken in and routed players' packets go back through it. Replaces a tunnel there.
    pub fn tunnel_open(&self, relay: SocketAddr, keys: Keys, loopback_players: bool) {
        let shared = self.shared();
        let mut routing = shared.routing.lock();
        shared.tunnelled.store(true, Ordering::Release);
        routing.tunnels.routes.forget_relay(relay);
        routing.tunnels.peers.insert(
            relay,
            Peer {
                keys,
                sent: 0,
                window: Window::new(),
                loopback_players,
                pongs: VecDeque::new(),
            },
        );
    }

    /// Closes the tunnel at `relay`; its players' routes end with it.
    pub fn tunnel_close(&self, relay: SocketAddr) {
        let mut routing = self.shared().routing.lock();
        routing.tunnels.peers.remove(&relay);
        routing.tunnels.routes.forget_relay(relay);
    }

    /// Pings the relay with a frame of `bytes` bytes and waits for its pong (which comes back
    /// the same size) until `deadline`: the round trip, or an error.
    pub fn tunnel_ping(
        &self,
        relay: SocketAddr,
        bytes: usize,
        deadline: Instant,
    ) -> io::Result<Duration> {
        let mut id = [0u8; PING_ID_BYTES];
        provider()
            .secure_random
            .fill(&mut id)
            .map_err(|_| io::Error::other("no randomness for a ping"))?;
        let id = u64::from_be_bytes(id);
        let shared = self.shared();
        let mut routing = shared.routing.lock();
        let sent = Instant::now();
        if !routing.send_ping(&*shared.link, relay, id, bytes) {
            return Err(no_tunnel());
        }
        loop {
            if routing.take_pong(relay, id)? {
                return Ok(sent.elapsed());
            }
            if shared.is_stopped() {
                return Err(deadline_passed());
            }
            routing = routing.wait(&shared.beside_ready, Some(deadline))?;
        }
    }

    /// What the tunnels refused or dropped so far.
    pub fn tunnel_counts(&self) -> TunnelCounts {
        let routing = self.shared().routing.lock();
        TunnelCounts {
            strangers_dropped: routing.strangers_dropped,
            ..routing.tunnels.counts
        }
    }

    /// The relay `player` was last heard through, if it is routed.
    pub fn tunnel_route(&self, player: SocketAddr) -> Option<SocketAddr> {
        let routing = self.shared().routing.lock();
        routing.tunnels.routes.last_relay(&player)
    }

    /// The relay a connection's packets last came through (none: directly).
    pub(crate) fn via(&self, slot: &Slot) -> Option<SocketAddr> {
        let remote = slot.entry.lock().as_ref()?.conn.remote_address();
        self.tunnel_route(remote)
    }
}
