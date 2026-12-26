// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What application threads ask of an endpoint: connect, accept, datagrams, close, and waiting
//! for a connection's state.

use std::{
    io,
    net::SocketAddr,
    sync::{Arc, Condvar, Mutex, MutexGuard},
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

use super::per_ip::handshakes_for;
use super::state::{Command, Entry, Slot, State};
use super::{Endpoint, deadline_passed, lock};

impl Endpoint {
    /// The local address of the socket.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        lock(&self.shared().state).link.local_addr()
    }

    /// The buffers the system gave the UDP socket (none on an in-memory network).
    pub fn socket_buffers(&self) -> Option<SocketBuffers> {
        lock(&self.shared().state).link.buffers()
    }

    /// From now on, at most `limit` connections open at once from one IP address (an IPv6
    /// address counts as its /64 network), at least one and at most every connection the
    /// endpoint takes ([`crate::Limits::max_connections`]); connections open now stay. The
    /// handshakes an address may start in a window follow: enough to open all `limit` in one,
    /// never fewer than the default [`crate::HANDSHAKES_PER_IP`]. Loopback sources stay exempt
    /// when the limits say so.
    pub fn limit_connections_per_ip(&self, limit: usize) {
        let limits = &mut lock(&self.shared().state).config.limits;
        limits.connections_per_ip = limit.clamp(1, limits.max_connections.max(1));
        limits.handshakes_per_ip = handshakes_for(limits.connections_per_ip);
    }

    /// From now on, the addresses in `networks` are shared addresses ([`crate::Limits::shared`]),
    /// in place of any listed before; connections open now stay counted as they were.
    pub fn share_addresses(&self, networks: Vec<Network>) {
        lock(&self.shared().state).config.limits.shared = networks;
    }

    /// From now on, at most `limit` connections open at once from one shared address, at least
    /// one and at most every connection the endpoint takes; the handshakes a shared address
    /// may start in a window follow as they do for [`Endpoint::limit_connections_per_ip`].
    pub fn limit_shared_addresses(&self, limit: usize) {
        let limits = &mut lock(&self.shared().state).config.limits;
        limits.shared_connections = limit.clamp(1, limits.max_connections.max(1));
        limits.shared_handshakes = handshakes_for(limits.shared_connections);
    }

    /// Connection attempts refused since the endpoint started because their address held as
    /// many connections as the limits per address allow, or started as many handshakes lately;
    /// not those refused because the endpoint was full or closing. A client that sends its first
    /// packet again before the refusal reaches it counts again.
    pub fn refused_per_address(&self) -> u64 {
        lock(&self.shared().state).refused_per_ip
    }

    /// The working time of the endpoint's I/O thread: every packet in and out is its work.
    pub fn work(&self) -> &Meter {
        &self.shared().work
    }

    /// Connections open now, handshakes included.
    pub fn connections(&self) -> usize {
        lock(&self.shared().state).entries.len()
    }

    /// Connects to a server and waits for the handshake (at most the config's
    /// `connect_timeout`). With [`Trust::Loopback`] a non-loopback address is refused before any
    /// packet is sent.
    pub fn connect(&self, server: SocketAddr, trust: Trust) -> Result<Connection, Reason> {
        let alpn = lock(&self.shared().state).config.alpn.clone();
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
            let mut state = lock(&self.shared().state);
            if state.closing || state.stopped {
                return Err(Reason::Stopped);
            }
            let tls = client_tls(trust, alpn, state.config.keylog.as_deref(), seen.clone())
                .map_err(|error| Reason::Transport(error.to_string()))?;
            let crypto = QuicClientConfig::try_from(Arc::new(tls))
                .map_err(|error| Reason::Transport(error.to_string()))?;
            let mut client = quinn_proto::ClientConfig::new(Arc::new(crypto));
            client
                .transport_config(state.config.transport())
                .token_store(Arc::new(NoneTokenStore));
            let now = Instant::now();
            let deadline = now + state.config.connect_timeout;
            let (handle, conn) = state
                .endpoint
                .connect(now, client, server, SERVER_NAME)
                .map_err(|error| Reason::Transport(error.to_string()))?;
            let connection = self.insert(&mut state, handle, conn, Some(seen), None);
            state.touch(handle.0);
            (connection, deadline)
        };
        self.shared().wake();
        let result = self.wait(connection.slot(), Some(deadline), |state, slot| {
            Ok(state.entry(slot)?.connected.then_some(()))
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
        lock(&self.shared().state).direct_peers.insert(address);
    }

    /// The next connection whose handshake finished (server), waiting for one.
    pub fn accept(&self, deadline: Option<Instant>) -> io::Result<Connection> {
        let shared = self.shared();
        let mut state = lock(&shared.state);
        loop {
            while let Some(handle) = state.accepted.pop_front() {
                if let Some(connection) = self.adopt(&mut state, handle) {
                    return Ok(connection);
                }
            }
            if state.closing || state.stopped {
                return Err(Reason::Stopped.into());
            }
            state = wait_on(&shared.accept_ready, state, deadline)?;
        }
    }

    /// The next datagram from any connection, waiting for one. Datagrams of connections not
    /// yet accepted are left for later. A server takes them with
    /// `Endpoint::serve_datagrams` instead.
    pub fn recv_datagram(&self, deadline: Option<Instant>) -> io::Result<(Connection, Bytes)> {
        let shared = self.shared();
        let mut state = lock(&shared.state);
        loop {
            while let Some(handle) = state.datagrams.pop_front() {
                let Some(entry) = state.entries.get_mut(&handle) else {
                    continue;
                };
                entry.queued_datagrams = false;
                let Some(owner) = entry.handle.upgrade() else {
                    continue;
                };
                if let Some(data) = entry.conn.datagrams().recv() {
                    // There may be more; the next pop finds out.
                    entry.queued_datagrams = true;
                    state.datagrams.push_back(handle);
                    return Ok((Connection(owner), data));
                }
            }
            if state.closing || state.stopped {
                return Err(Reason::Stopped.into());
            }
            state = wait_on(&shared.datagram_ready, state, deadline)?;
        }
    }

    /// Closes every connection with a code and reason and refuses new ones (a server stopping).
    /// Waiting handles return errors.
    pub fn close(&self, code: u32, reason: &str) {
        let shared = self.shared();
        {
            let mut state = lock(&shared.state);
            state.closing = true;
            state.endpoint.set_server_config(None);
            let handles: Vec<usize> = state.entries.keys().copied().collect();
            for handle in handles {
                state.close(
                    handle,
                    VarInt::from_u32(code),
                    reason,
                    Reason::Local {
                        code: u64::from(code),
                        reason: reason.to_owned(),
                    },
                );
            }
        }
        shared.accept_ready.notify_all();
        shared.datagram_ready.notify_all();
        shared.wake();
    }

    /// Waits until every connection has finished closing (its last packets are out).
    pub fn wait_idle(&self, deadline: Option<Instant>) -> bool {
        let shared = self.shared();
        let mut state = lock(&shared.state);
        while !state.entries.is_empty() && !state.stopped {
            match wait_on(&shared.accept_ready, state, deadline) {
                Ok(next) => state = next,
                Err(_) => return false,
            }
        }
        true
    }

    /// Moves a client to a new local socket (a new port) and tells every connection, which
    /// migrates to it. Also done by itself, at most once a second, when sends fail with a
    /// network error.
    pub fn rebind(&self) -> io::Result<()> {
        let mut state = lock(&self.shared().state);
        state.rebind(Instant::now())?;
        drop(state);
        self.shared().wake();
        Ok(())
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
        {
            let mut state = lock(&self.shared().state);
            if state.entry(slot).is_ok() {
                state.close(slot.handle, code, reason, why);
            } else {
                let _ = slot.closed.set(why);
            }
        }
        slot.ready.notify_all();
        self.shared().wake();
    }

    /// Reads something of a live connection.
    pub(crate) fn peek<T>(
        &self,
        slot: &Arc<Slot>,
        read: impl FnOnce(&mut Entry) -> T,
    ) -> Option<T> {
        let mut state = lock(&self.shared().state);
        state.entry(slot).ok().map(read)
    }

    /// Runs `attempt` under the mutex until it gives a value or an error, waiting on the
    /// connection's condition variable in between. Ends with the connection's reason once it is
    /// closed, or `TimedOut` (without a reason) at the deadline.
    pub(crate) fn wait<T>(
        &self,
        slot: &Arc<Slot>,
        deadline: Option<Instant>,
        mut attempt: impl FnMut(&mut State, &Slot) -> io::Result<Option<T>>,
    ) -> io::Result<T> {
        let shared = self.shared();
        let mut state = lock(&shared.state);
        loop {
            let outcome = attempt(&mut state, slot);
            if std::mem::take(&mut state.wake) {
                shared.wake();
            }
            match outcome {
                Ok(Some(value)) => return Ok(value),
                Err(error) => return Err(error),
                Ok(None) => {}
            }
            if let Some(reason) = slot.closed.get() {
                return Err(reason.clone().into());
            }
            if state.stopped {
                return Err(Reason::Stopped.into());
            }
            state = wait_on(&slot.ready, state, deadline)?;
        }
    }
}

pub(super) fn wait_on<'a>(
    condvar: &Condvar,
    guard: MutexGuard<'a, State>,
    deadline: Option<Instant>,
) -> io::Result<MutexGuard<'a, State>> {
    match deadline {
        None => Ok(condvar
            .wait(guard)
            .unwrap_or_else(|poison| poison.into_inner())),
        Some(deadline) => {
            let now = Instant::now();
            if now >= deadline {
                return Err(deadline_passed());
            }
            let (guard, _) = condvar
                .wait_timeout(guard, deadline - now)
                .unwrap_or_else(|poison| poison.into_inner());
            Ok(guard)
        }
    }
}
