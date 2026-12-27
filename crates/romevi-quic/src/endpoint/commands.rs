// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What application threads ask of an endpoint: connect, accept, datagrams, close, and waiting
//! for a connection's state.

use std::{
    io,
    net::SocketAddr,
    sync::{Arc, Mutex, atomic::Ordering},
    time::Instant,
};

use bytes::Bytes;
use quinn_proto::{NoneTokenStore, VarInt, crypto::rustls::QuicClientConfig};

use crate::{
    Network,
    buffers::SocketBuffers,
    config::SERVER_NAME,
    connection::{Connection, Reason},
    meter::Meter,
    trust::{Seen, Trust, client_tls},
};

use super::Endpoint;
use super::per_ip::handshakes_for;
use super::state::{Command, Entry, Slot};

impl Endpoint {
    /// The local address of the socket.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.shared().link.local_addr()
    }

    /// The buffers the system gave the UDP socket (none on an in-memory network).
    pub fn socket_buffers(&self) -> Option<SocketBuffers> {
        self.shared().link.buffers()
    }

    /// From now on, at most `limit` connections open at once from one IP address (an IPv6
    /// address counts as its /64 network), at least one and at most every connection the
    /// endpoint takes ([`crate::Limits::max_connections`]); connections open now stay. The
    /// handshakes an address may start in a window follow: enough to open all `limit` in one,
    /// never fewer than the default [`crate::HANDSHAKES_PER_IP`]. Loopback sources stay exempt
    /// when the limits say so.
    pub fn limit_connections_per_ip(&self, limit: usize) {
        let limits = &mut self.shared().routing.lock().config.limits;
        limits.connections_per_ip = limit.clamp(1, limits.max_connections.max(1));
        limits.handshakes_per_ip = handshakes_for(limits.connections_per_ip);
    }

    /// From now on, the addresses in `networks` are shared addresses ([`crate::Limits::shared`]),
    /// in place of any listed before; connections open now stay counted as they were.
    pub fn share_addresses(&self, networks: Vec<Network>) {
        self.shared().routing.lock().config.limits.shared = networks;
    }

    /// From now on, at most `limit` connections open at once from one shared address, at least
    /// one and at most every connection the endpoint takes; the handshakes a shared address
    /// may start in a window follow as they do for [`Endpoint::limit_connections_per_ip`].
    pub fn limit_shared_addresses(&self, limit: usize) {
        let limits = &mut self.shared().routing.lock().config.limits;
        limits.shared_connections = limit.clamp(1, limits.max_connections.max(1));
        limits.shared_handshakes = handshakes_for(limits.shared_connections);
    }

    /// Connection attempts refused since the endpoint started because their address held as
    /// many connections as the limits per address allow, or started as many handshakes lately;
    /// not those refused because the endpoint was full or closing. A client that sends its first
    /// packet again before the refusal reaches it counts again.
    pub fn refused_per_address(&self) -> u64 {
        self.shared().routing.lock().refused_per_ip
    }

    /// The working time of the socket's thread: it reads every packet, and on an endpoint
    /// without lanes it opens, seals and sends them all.
    pub fn work(&self) -> &Meter {
        &self.shared().own.work
    }

    /// Datagrams the socket took in since the endpoint started, whatever they were (QUIC's or
    /// beside it, for a connection or not). Zero after a failed connect means nothing came
    /// back at all.
    pub fn heard(&self) -> u64 {
        self.shared().heard.load(Ordering::Relaxed)
    }

    /// Connections open now, handshakes included.
    pub fn connections(&self) -> usize {
        self.shared().routing.lock().connections.len()
    }

    /// Connects to a server and waits for the handshake (at most the config's
    /// `connect_timeout`). With [`Trust::Loopback`] a non-loopback address is refused before any
    /// packet is sent.
    pub fn connect(&self, server: SocketAddr, trust: Trust) -> Result<Connection, Reason> {
        let alpn = self.shared().routing.lock().config.alpn.clone();
        self.connect_as(server, trust, &alpn)
    }

    /// [`Endpoint::connect`] offering another ALPN than the endpoint's own: a game server's
    /// endpoint dials its relay's link (`romevi-relay/1`) from the socket its players use.
    pub fn connect_as(
        &self,
        server: SocketAddr,
        trust: Trust,
        alpn: &[u8],
    ) -> Result<Connection, Reason> {
        if trust == Trust::Loopback && !server.ip().to_canonical().is_loopback() {
            return Err(Reason::NotLoopback);
        }
        let seen = Arc::new(Mutex::new(Seen::default()));
        let (connection, deadline) = {
            let mut routing = self.shared().routing.lock();
            if routing.closing || self.shared().is_stopped() {
                return Err(Reason::Stopped);
            }
            let config = &routing.config;
            let tls = client_tls(trust, alpn, config.keylog.as_deref(), seen.clone())
                .map_err(|error| Reason::Transport(error.to_string()))?;
            let crypto = QuicClientConfig::try_from(Arc::new(tls))
                .map_err(|error| Reason::Transport(error.to_string()))?;
            let mut client = quinn_proto::ClientConfig::new(Arc::new(crypto));
            client
                .transport_config(config.transport())
                .token_store(Arc::new(NoneTokenStore));
            let now = Instant::now();
            let deadline = now + config.connect_timeout;
            let dialled = routing
                .endpoint
                .connect(now, client, server, SERVER_NAME)
                .map_err(|error| Reason::Transport(error.to_string()))?;
            (self.dialled(&mut routing, dialled, seen), deadline)
        };
        self.shared().want(connection.slot());
        let result = self.wait(connection.slot(), Some(deadline), |entry| {
            Ok(entry.connected.then_some(()))
        });
        match result {
            Ok(()) => Ok(connection),
            Err(error) => {
                let reason = Reason::of(&error).cloned().unwrap_or(Reason::TimedOut);
                self.close_connection(connection.slot(), VarInt::from_u32(0), "", reason.clone());
                Err(reason)
            }
        }
    }

    /// Lets `address` (a relay's link) reach this endpoint's QUIC whatever [`crate::Direct`]
    /// says. Set before dialling it.
    pub fn direct_peer(&self, address: SocketAddr) {
        self.shared().routing.lock().direct_peers.insert(address);
    }

    /// The next connection whose handshake finished (server), waiting for one.
    pub fn accept(&self, deadline: Option<Instant>) -> io::Result<Connection> {
        let shared = self.shared();
        loop {
            let mut routing = shared.routing.lock();
            let slot = loop {
                if let Some(slot) = routing.accepted.pop_front() {
                    break slot;
                }
                if routing.closing || shared.is_stopped() {
                    return Err(Reason::Stopped.into());
                }
                routing = routing.wait(&shared.accept_ready, deadline)?;
            };
            drop(routing);
            // One that ended meanwhile is nobody's.
            if slot.entry.lock().is_some() {
                let connection = slot.adopt(self);
                self.shared().look_for_datagrams(&slot);
                return Ok(connection);
            }
        }
    }

    /// The next datagram from any connection, waiting for one. Datagrams of connections not
    /// yet accepted are left for later. A server takes them with
    /// `Endpoint::serve_datagrams` instead.
    pub fn recv_datagram(&self, deadline: Option<Instant>) -> io::Result<(Connection, Bytes)> {
        let shared = self.shared();
        loop {
            let mut routing = shared.routing.lock();
            let slot = loop {
                if let Some(slot) = routing.datagrams.pop_front() {
                    break slot;
                }
                if routing.closing || shared.is_stopped() {
                    return Err(Reason::Stopped.into());
                }
                routing = routing.wait(&shared.datagram_ready, deadline)?;
            };
            drop(routing);
            if let Some(received) = self.take_datagram(&slot) {
                return Ok(received);
            }
        }
    }

    /// A datagram of `slot`, which stood in the queue of those that have some: it stands there
    /// again when it gave one, as there may be more.
    fn take_datagram(&self, slot: &Arc<Slot>) -> Option<(Connection, Bytes)> {
        let (owner, datagram) = {
            let mut guard = slot.entry.lock();
            let entry = guard.as_mut()?;
            // Asked with the lock held: whoever accepts the connection after this finds it not
            // queued ([`Shared::look_for_datagrams`]). Let go of without it: it may be the last.
            let owner = slot.owned();
            let datagram = match owner.is_some() {
                true => entry.conn.datagrams().recv(),
                false => None,
            };
            entry.queued_datagrams = datagram.is_some();
            entry.early_datagrams = owner.is_none();
            (owner, datagram)
        };
        let received = owner.zip(datagram)?;
        let mut routing = self.shared().routing.lock();
        routing.datagrams.push_back(Arc::clone(slot));
        Some(received)
    }

    /// Closes every connection with a code and reason and refuses new ones (a server stopping).
    /// Waiting handles return errors.
    pub fn close(&self, code: u32, reason: &str) {
        let shared = self.shared();
        {
            let mut routing = shared.routing.lock();
            routing.closing = true;
            routing.endpoint.set_server_config(None);
        }
        for slot in shared.slots() {
            let why = Reason::Local {
                code: u64::from(code),
                reason: reason.to_owned(),
            };
            shared.close(&slot, VarInt::from_u32(code), reason, why);
        }
        shared.accept_ready.notify_all();
        shared.datagram_ready.notify_all();
    }

    /// Waits until every connection has finished closing (its last packets are out).
    pub fn wait_idle(&self, deadline: Option<Instant>) -> bool {
        let shared = self.shared();
        let mut routing = shared.routing.lock();
        while !routing.connections.is_empty() && !shared.is_stopped() {
            match routing.wait(&shared.accept_ready, deadline) {
                Ok(next) => routing = next,
                Err(_) => return false,
            }
        }
        true
    }

    /// Moves a client to a new local socket (a new port) and tells every connection, which
    /// migrates to it. Also done by itself, at most once a second, when sends fail with a
    /// network error.
    pub fn rebind(&self) -> io::Result<()> {
        self.shared().rebind()
    }

    pub(crate) fn release(&self, slot: Arc<Slot>) {
        self.shared().command(Command::Release(slot));
    }

    pub(crate) fn close_connection(
        &self,
        slot: &Arc<Slot>,
        code: VarInt,
        reason: &str,
        why: Reason,
    ) {
        self.shared().close(slot, code, reason, why);
    }

    /// Reads something of a live connection.
    pub(crate) fn peek<T>(
        &self,
        slot: &Arc<Slot>,
        read: impl FnOnce(&mut Entry) -> T,
    ) -> Option<T> {
        slot.entry.lock().as_mut().map(read)
    }

    /// Runs `attempt` under the connection's lock until it gives a value or an error, waiting
    /// on the connection's condition variable in between. Ends with the connection's reason
    /// once it is closed, or `TimedOut` (without a reason) at the deadline. What `attempt`
    /// touched is sent soon.
    pub(crate) fn wait<T>(
        &self,
        slot: &Arc<Slot>,
        deadline: Option<Instant>,
        mut attempt: impl FnMut(&mut Entry) -> io::Result<Option<T>>,
    ) -> io::Result<T> {
        let shared = self.shared();
        let mut guard = slot.entry.lock();
        loop {
            let entry = guard.as_mut().ok_or_else(|| slot.gone())?;
            let outcome = attempt(entry);
            if entry.was_touched() {
                shared.want(slot);
            }
            match outcome {
                Ok(Some(value)) => return Ok(value),
                Err(error) => return Err(error),
                Ok(None) => {}
            }
            if let Some(reason) = slot.closed.get() {
                return Err(reason.clone().into());
            }
            if shared.is_stopped() {
                return Err(Reason::Stopped.into());
            }
            guard = guard.wait(&slot.ready, deadline)?;
        }
    }
}
