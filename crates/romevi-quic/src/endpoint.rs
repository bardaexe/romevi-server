// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! An endpoint: one UDP socket, one `quinn_proto::Endpoint` with all its connections behind one
//! mutex, and one std I/O thread (`romevi-quic`) that drives them.
//!
//! The I/O thread waits in `mio` until a packet arrives, a QUIC timer is due or an application
//! thread wakes it; then it reads every datagram, runs the timers, sends what the connections
//! have to send and notifies the waiting handles. Application threads take the mutex briefly,
//! change quinn's buffers and wake the I/O thread. No application lock is ever taken while the
//! endpoint's mutex is held: handles release their connection through a separate command list.

use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    fmt, io,
    net::{IpAddr, SocketAddr},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use bytes::Bytes;
use mio::{Events, Poll, Registry, Token, Waker};
use quinn_proto::{
    ConnectionHandle, DatagramEvent, Dir, EcnCodepoint, EndpointConfig, Event, Incoming,
    NoneTokenStore, StreamEvent, StreamId, Transmit, ValidationTokenConfig, VarInt,
    crypto::rustls::{QuicClientConfig, QuicServerConfig},
};

use crate::{
    config::{Config, MAX_UDP_PAYLOAD, SERVER_NAME},
    connection::{Connection, Handle, Reason},
    identity::Identity,
    link::{Link, MemoryLink, Packet, Received, UdpLink},
    trust::{Fingerprint, Seen, Trust, client_tls},
};

const LINK: Token = Token(0);
const WAKE: Token = Token(1);

/// Datagrams read per pass before the connections are driven.
const RECEIVE_BATCH: usize = 64;

/// Batches read per pass.
const RECEIVE_PASSES: usize = 4;

/// How soon a send that would block is tried again, writable event or not.
const BLOCKED_RETRY: Duration = Duration::from_millis(2);

/// A client rebinds its socket at most this often after network errors.
const REBIND_GAP: Duration = Duration::from_secs(1);

/// A QUIC endpoint (server or client). Clones share it; connections keep it alive. The I/O
/// thread stops when the last clone and the last connection are gone.
#[derive(Clone)]
pub struct Endpoint(Arc<Owner>);

struct Owner {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.shared.command(Command::Stop);
        if let Some(thread) = self.thread.take()
            && thread.thread().id() != std::thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

impl fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Endpoint")
            .field("local", &self.local_addr().ok())
            .finish()
    }
}

pub(crate) struct Shared {
    state: Mutex<State>,
    waker: Arc<Waker>,
    wake_pending: AtomicBool,
    commands: Mutex<Vec<Command>>,
    accept_ready: Condvar,
    datagram_ready: Condvar,
}

enum Command {
    /// The last handle of a connection was dropped: close it with code 0.
    Release(Arc<Slot>),
    Stop,
}

/// What handles share with the I/O thread about one connection.
pub(crate) struct Slot {
    pub(crate) handle: usize,
    /// A number no other connection of this process has: what [`Connection::id`] gives.
    pub(crate) id: u64,
    pub(crate) ready: Condvar,
    pub(crate) closed: OnceLock<Reason>,
    pub(crate) key: OnceLock<Fingerprint>,
}

impl Slot {
    fn new(handle: usize) -> Arc<Self> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Arc::new(Self {
            handle,
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            ready: Condvar::new(),
            closed: OnceLock::new(),
            key: OnceLock::new(),
        })
    }
}

pub(crate) struct Entry {
    pub(crate) conn: quinn_proto::Connection,
    pub(crate) incoming: VecDeque<StreamId>,
    pub(crate) acknowledged: HashSet<StreamId>,
    slot: Arc<Slot>,
    handle: Weak<Handle>,
    connected: bool,
    seen: Option<Arc<Mutex<Seen>>>,
    counted_ip: Option<IpAddr>,
    timer: Option<Instant>,
    dirty: bool,
    queued_datagrams: bool,
}

#[derive(Default)]
struct PerIp {
    connections: usize,
    handshakes: VecDeque<Instant>,
}

struct Blocked {
    data: Vec<u8>,
    destination: SocketAddr,
    source: Option<IpAddr>,
    ecn: Option<u8>,
    segment_size: Option<usize>,
}

pub(crate) struct State {
    endpoint: quinn_proto::Endpoint,
    link: Box<dyn Link>,
    registry: Registry,
    config: Config,
    server: bool,
    entries: HashMap<usize, Entry>,
    timers: BTreeSet<(Instant, usize)>,
    dirty: Vec<usize>,
    starved: Vec<usize>,
    accepted: VecDeque<usize>,
    datagrams: VecDeque<usize>,
    per_ip: HashMap<IpAddr, PerIp>,
    blocked: Option<Blocked>,
    /// The last pass stopped reading before the socket was empty (or failed): read again after
    /// this long.
    unread: Option<Duration>,

    closing: bool,
    stopped: bool,
    rebind_due: bool,
    last_rebind: Option<Instant>,
    /// An application thread changed a connection: the I/O thread must run.
    wake: bool,
    notify_accept: bool,
    notify_datagrams: bool,
    transmit: Vec<u8>,
    received: Vec<Received>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn deadline_passed() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "deadline passed")
}

impl Endpoint {
    /// A server listening on a UDP address with this identity.
    pub fn server(address: SocketAddr, identity: &Identity, config: Config) -> io::Result<Self> {
        Self::start(Box::new(UdpLink::bind(address)?), Some(identity), config)
    }

    /// A server on an in-memory network (tests).
    pub fn server_on(link: MemoryLink, identity: &Identity, config: Config) -> io::Result<Self> {
        Self::start(Box::new(link), Some(identity), config)
    }

    /// A client bound to a local address (`0.0.0.0:0` or `[::]:0`, of the server's family).
    pub fn client(bind: SocketAddr, config: Config) -> io::Result<Self> {
        Self::start(Box::new(UdpLink::bind(bind)?), None, config)
    }

    /// A client whose socket matches the server's address family.
    pub fn client_for(server: SocketAddr, config: Config) -> io::Result<Self> {
        let bind: SocketAddr = match server {
            SocketAddr::V4(_) => (std::net::Ipv4Addr::UNSPECIFIED, 0).into(),
            SocketAddr::V6(_) => (std::net::Ipv6Addr::UNSPECIFIED, 0).into(),
        };
        Self::client(bind, config)
    }

    /// A client on an in-memory network (tests).
    pub fn client_on(link: MemoryLink, config: Config) -> io::Result<Self> {
        Self::start(Box::new(link), None, config)
    }

    fn start(
        mut link: Box<dyn Link>,
        identity: Option<&Identity>,
        config: Config,
    ) -> io::Result<Self> {
        let poll = Poll::new()?;
        let waker = Arc::new(Waker::new(poll.registry(), WAKE)?);
        let registry = poll.registry().try_clone()?;
        link.register(&registry, LINK, &waker)?;

        let mut endpoint_config = EndpointConfig::default();
        endpoint_config
            .max_udp_payload_size(MAX_UDP_PAYLOAD)
            .map_err(io::Error::other)?;
        let server_config = match identity {
            Some(identity) => {
                let tls = identity
                    .server_tls(&config.alpn, config.keylog.as_deref())
                    .map_err(io::Error::other)?;
                let crypto = QuicServerConfig::try_from(Arc::new(tls)).map_err(io::Error::other)?;
                let mut server = quinn_proto::ServerConfig::with_crypto(Arc::new(crypto));
                let mut tokens = ValidationTokenConfig::default();
                tokens.sent(0);
                server
                    .transport_config(config.transport())
                    .migration(true)
                    .validation_token_config(tokens);
                Some(Arc::new(server))
            }
            None => None,
        };
        let endpoint = quinn_proto::Endpoint::new(
            Arc::new(endpoint_config),
            server_config,
            !link.may_fragment(),
            None,
        );
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                endpoint,
                link,
                registry,
                server: identity.is_some(),
                config,
                entries: HashMap::new(),
                timers: BTreeSet::new(),
                dirty: Vec::new(),
                starved: Vec::new(),
                accepted: VecDeque::new(),
                datagrams: VecDeque::new(),
                per_ip: HashMap::new(),
                blocked: None,
                unread: None,
                closing: false,
                stopped: false,
                rebind_due: false,
                last_rebind: None,
                wake: false,
                notify_accept: false,
                notify_datagrams: false,
                transmit: Vec::with_capacity(usize::from(MAX_UDP_PAYLOAD) * 10),
                received: Vec::with_capacity(RECEIVE_BATCH),
            }),
            waker,
            wake_pending: AtomicBool::new(false),
            commands: Mutex::new(Vec::new()),
            accept_ready: Condvar::new(),
            datagram_ready: Condvar::new(),
        });
        let thread = {
            let shared = shared.clone();
            std::thread::Builder::new()
                .name("romevi-quic".into())
                .spawn(move || run(shared, poll))?
        };
        Ok(Self(Arc::new(Owner {
            shared,
            thread: Some(thread),
        })))
    }

    fn shared(&self) -> &Arc<Shared> {
        &self.0.shared
    }

    /// The local address of the socket.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        lock(&self.shared().state).link.local_addr()
    }

    /// Connections open now, handshakes included.
    pub fn connections(&self) -> usize {
        lock(&self.shared().state).entries.len()
    }

    /// Connects to a server and waits for the handshake (at most the config's
    /// `connect_timeout`). With [`Trust::Loopback`] a non-loopback address is refused before any
    /// packet is sent.
    pub fn connect(&self, server: SocketAddr, trust: Trust) -> Result<Connection, Reason> {
        if trust == Trust::Loopback && !server.ip().to_canonical().is_loopback() {
            return Err(Reason::NotLoopback);
        }
        let seen = Arc::new(Mutex::new(Seen::default()));
        let (connection, deadline) = {
            let mut state = lock(&self.shared().state);
            if state.closing || state.stopped {
                return Err(Reason::Stopped);
            }
            let tls = client_tls(
                trust,
                &state.config.alpn,
                state.config.keylog.as_deref(),
                seen.clone(),
            )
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

    /// The next datagram from any connection (server's state thread), waiting for one.
    /// Datagrams of connections not yet accepted are left for later.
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

    fn insert(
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

    /// Gives an accepted connection its first handle.
    fn adopt(&self, state: &mut State, handle: usize) -> Option<Connection> {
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

fn wait_on<'a>(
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

impl Shared {
    fn wake(&self) {
        if !self.wake_pending.swap(true, Ordering::AcqRel) {
            let _ = self.waker.wake();
        }
    }

    fn command(&self, command: Command) {
        lock(&self.commands).push(command);
        // A stop must always reach the thread, even with a wake already pending.
        let _ = self.waker.wake();
    }
}

impl Entry {
    fn new(
        conn: quinn_proto::Connection,
        slot: Arc<Slot>,
        seen: Option<Arc<Mutex<Seen>>>,
        counted_ip: Option<IpAddr>,
    ) -> Self {
        Self {
            conn,
            incoming: VecDeque::new(),
            acknowledged: HashSet::new(),
            slot,
            handle: Weak::new(),
            connected: false,
            seen,
            counted_ip,
            timer: None,
            dirty: false,
            queued_datagrams: false,
        }
    }
}

impl State {
    /// The live entry of a handle's slot, or the connection's reason as an error.
    pub(crate) fn entry(&mut self, slot: &Slot) -> io::Result<&mut Entry> {
        match self.entries.get_mut(&slot.handle) {
            Some(entry) if std::ptr::eq(Arc::as_ptr(&entry.slot), slot) => Ok(entry),
            _ => Err(slot.closed.get().cloned().unwrap_or(Reason::Stopped).into()),
        }
    }

    /// An application thread changed this connection: drive it soon.
    pub(crate) fn touch(&mut self, handle: usize) {
        self.mark(handle);
        self.wake = true;
    }

    fn mark(&mut self, handle: usize) {
        if let Some(entry) = self.entries.get_mut(&handle)
            && !entry.dirty
        {
            entry.dirty = true;
            self.dirty.push(handle);
        }
    }

    fn close(&mut self, handle: usize, code: VarInt, reason: &str, why: Reason) {
        let Some(entry) = self.entries.get_mut(&handle) else {
            return;
        };
        let _ = entry.slot.closed.set(why);
        if !entry.conn.is_closed() {
            entry.conn.close(
                Instant::now(),
                code,
                Bytes::copy_from_slice(reason.as_bytes()),
            );
        }
        entry.slot.ready.notify_all();
        self.mark(handle);
    }

    fn rebind(&mut self, now: Instant) -> io::Result<()> {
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
    fn timeout(&self, now: Instant) -> Option<Duration> {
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

    fn send(&mut self, packet: &Packet<'_>) -> io::Result<()> {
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

    fn send_transmit(&mut self, transmit: &Transmit) -> bool {
        if self.blocked.is_some() {
            // The socket is full; this packet is lost and QUIC recovers it.
            return false;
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
    fn watch_writable(&mut self) {
        let wanted = self.blocked.is_some();
        let _ = self.link.watch_writable(&self.registry, LINK, wanted);
    }

    fn retry_blocked(&mut self) {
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
    fn receive(&mut self, now: Instant) {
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

    fn datagram(&mut self, now: Instant, datagram: Received) {
        let mut buf = std::mem::take(&mut self.transmit);
        buf.clear();
        let event = self.endpoint.handle(
            now,
            datagram.source,
            datagram.destination,
            datagram.ecn.and_then(EcnCodepoint::from_bits),
            datagram.data,
            &mut buf,
        );
        self.transmit = buf;
        match event {
            Some(DatagramEvent::ConnectionEvent(handle, event)) => {
                if let Some(entry) = self.entries.get_mut(&handle.0) {
                    entry.conn.handle_event(event);
                    self.mark(handle.0);
                }
            }
            Some(DatagramEvent::NewConnection(incoming)) => self.incoming(now, incoming),
            Some(DatagramEvent::Response(transmit)) => {
                self.send_transmit(&transmit);
            }
            None => {}
        }
    }

    fn incoming(&mut self, now: Instant, incoming: Incoming) {
        let limits = self.config.limits.clone();
        let ip = incoming.remote_address().ip().to_canonical();
        let loopback = ip.is_loopback();
        if !self.server || self.closing || self.entries.len() >= limits.max_connections {
            return self.refuse(incoming);
        }
        if !incoming.remote_address_validated()
            && incoming.may_retry()
            && (!loopback || limits.retry_loopback)
        {
            let mut buf = std::mem::take(&mut self.transmit);
            buf.clear();
            match self.endpoint.retry(incoming, &mut buf) {
                Ok(transmit) => {
                    self.transmit = buf;
                    self.send_transmit(&transmit);
                }
                Err(error) => {
                    self.transmit = buf;
                    self.endpoint.ignore(error.into_incoming());
                }
            }
            return;
        }
        let counted_ip = if loopback && limits.exempt_loopback {
            None
        } else {
            let per_ip = self.per_ip.entry(ip).or_default();
            while per_ip
                .handshakes
                .front()
                .is_some_and(|at| now.saturating_duration_since(*at) >= limits.handshake_window)
            {
                per_ip.handshakes.pop_front();
            }
            if per_ip.connections >= limits.connections_per_ip
                || per_ip.handshakes.len() >= limits.handshakes_per_ip
            {
                return self.refuse(incoming);
            }
            per_ip.connections += 1;
            per_ip.handshakes.push_back(now);
            Some(ip)
        };
        let mut buf = std::mem::take(&mut self.transmit);
        buf.clear();
        match self.endpoint.accept(incoming, now, &mut buf, None) {
            Ok((handle, conn)) => {
                self.transmit = buf;
                let slot = Slot::new(handle.0);
                self.entries
                    .insert(handle.0, Entry::new(conn, slot, None, counted_ip));
                self.mark(handle.0);
            }
            Err(error) => {
                self.transmit = buf;
                if let Some(ip) = counted_ip {
                    self.forget_ip(ip);
                }
                if let Some(transmit) = error.response {
                    self.send_transmit(&transmit);
                }
            }
        }
    }

    fn refuse(&mut self, incoming: Incoming) {
        let mut buf = std::mem::take(&mut self.transmit);
        buf.clear();
        let transmit = self.endpoint.refuse(incoming, &mut buf);
        self.transmit = buf;
        self.send_transmit(&transmit);
    }

    fn forget_ip(&mut self, ip: IpAddr) {
        if let Some(per_ip) = self.per_ip.get_mut(&ip) {
            per_ip.connections = per_ip.connections.saturating_sub(1);
            if per_ip.connections == 0 && per_ip.handshakes.is_empty() {
                self.per_ip.remove(&ip);
            }
        }
    }

    fn expire(&mut self, now: Instant) {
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

    fn drive(&mut self, now: Instant) {
        // Driving may mark more connections (endpoint events); run until quiet.
        while !self.dirty.is_empty() {
            for handle in std::mem::take(&mut self.dirty) {
                self.drive_one(handle, now);
            }
        }
    }

    fn drive_one(&mut self, handle: usize, now: Instant) {
        let Some(entry) = self.entries.get_mut(&handle) else {
            return;
        };
        entry.dirty = false;
        let mut drained = false;
        let mut notify = false;
        for _ in 0..2 {
            drained |= self.endpoint_events(handle);
            notify |= self.events(handle);
            if !self.transmit_all(handle, now) {
                break;
            }
        }
        let Some(entry) = self.entries.get_mut(&handle) else {
            return;
        };
        if notify {
            entry.slot.ready.notify_all();
        }
        let timer = entry.conn.poll_timeout();
        if timer != entry.timer {
            if let Some(old) = entry.timer {
                self.timers.remove(&(old, handle));
            }
            if let Some(new) = timer {
                self.timers.insert((new, handle));
            }
            entry.timer = timer;
        }
        if drained {
            self.remove(handle);
        }
    }

    /// Sends what the connection has to send; false if the socket is blocked.
    fn transmit_all(&mut self, handle: usize, now: Instant) -> bool {
        if self.blocked.is_some() {
            if !self.starved.contains(&handle) {
                self.starved.push(handle);
            }
            return false;
        }
        let segments = self.link.max_segments();
        loop {
            let Some(entry) = self.entries.get_mut(&handle) else {
                return true;
            };
            let mut buf = std::mem::take(&mut self.transmit);
            buf.clear();
            let transmit = entry.conn.poll_transmit(now, segments, &mut buf);
            self.transmit = buf;
            let Some(transmit) = transmit else {
                return true;
            };
            if !self.send_transmit(&transmit) {
                self.starved.push(handle);
                return false;
            }
        }
    }

    /// Hands the connection's endpoint events to the endpoint; true once it is drained.
    fn endpoint_events(&mut self, handle: usize) -> bool {
        let Some(entry) = self.entries.get_mut(&handle) else {
            return false;
        };
        let mut drained = false;
        while let Some(event) = entry.conn.poll_endpoint_events() {
            drained |= event.is_drained();
            if let Some(reply) = self.endpoint.handle_event(ConnectionHandle(handle), event) {
                entry.conn.handle_event(reply);
            }
        }
        drained
    }

    /// Handles the connection's application events; true if a handle may want to know.
    fn events(&mut self, handle: usize) -> bool {
        let Some(entry) = self.entries.get_mut(&handle) else {
            return false;
        };
        let mut notify = false;
        while let Some(event) = entry.conn.poll() {
            notify = true;
            match event {
                Event::HandshakeDataReady => {}
                Event::Connected => {
                    entry.connected = true;
                    if let Some(seen) = &entry.seen
                        && let Some(key) = lock(seen).key
                    {
                        let _ = entry.slot.key.set(key);
                    }
                    if self.server && !self.closing {
                        self.accepted.push_back(handle);
                        self.notify_accept = true;
                    }
                }
                Event::ConnectionLost { reason } => {
                    let refused = entry.seen.as_ref().is_some_and(|seen| lock(seen).refused);
                    let _ = entry.slot.closed.set(Reason::from_quic(reason, refused));
                }
                Event::Stream(StreamEvent::Opened { dir }) => {
                    while let Some(id) = entry.conn.streams().accept(dir) {
                        if dir == Dir::Bi {
                            entry.incoming.push_back(id);
                        }
                    }
                }
                Event::Stream(StreamEvent::Finished { id }) => {
                    entry.acknowledged.insert(id);
                }
                Event::Stream(_) => {}
                Event::DatagramReceived => {
                    if !entry.queued_datagrams {
                        entry.queued_datagrams = true;
                        self.datagrams.push_back(handle);
                        self.notify_datagrams = true;
                    }
                }
                Event::DatagramsUnblocked => {}
            }
        }
        notify
    }

    fn remove(&mut self, handle: usize) {
        let Some(entry) = self.entries.remove(&handle) else {
            return;
        };
        if let Some(at) = entry.timer {
            self.timers.remove(&(at, handle));
        }
        if let Some(ip) = entry.counted_ip {
            self.forget_ip(ip);
        }
        let _ = entry
            .slot
            .closed
            .set(Reason::Transport("the connection ended".into()));
        entry.slot.ready.notify_all();
        // `wait_idle` sleeps on the accept condition variable.
        self.notify_accept = true;
    }
}

fn run(shared: Arc<Shared>, mut poll: Poll) {
    let mut events = Events::with_capacity(64);
    loop {
        let timeout = lock(&shared.state).timeout(Instant::now());
        if let Err(error) = poll.poll(&mut events, timeout)
            && error.kind() != io::ErrorKind::Interrupted
        {
            // Nothing sensible is left to do; let handles see the end.
            let mut state = lock(&shared.state);
            state.stopped = true;
            for entry in state.entries.values() {
                let _ = entry.slot.closed.set(Reason::Stopped);
                entry.slot.ready.notify_all();
            }
            drop(state);
            shared.accept_ready.notify_all();
            shared.datagram_ready.notify_all();
            return;
        }
        shared.wake_pending.store(false, Ordering::Release);
        let writable = events
            .iter()
            .any(|event| event.token() == LINK && event.is_writable());
        let commands = std::mem::take(&mut *lock(&shared.commands));
        let mut state = lock(&shared.state);
        let now = Instant::now();
        let mut stop = false;
        for command in commands {
            match command {
                Command::Release(slot) => {
                    if state.entry(&slot).is_ok() {
                        state.close(
                            slot.handle,
                            VarInt::from_u32(0),
                            "",
                            Reason::Local {
                                code: 0,
                                reason: String::new(),
                            },
                        );
                    }
                }
                Command::Stop => stop = true,
            }
        }
        if writable || state.blocked.is_some() {
            state.retry_blocked();
        }
        if state.rebind_due && state.last_rebind.is_none_or(|at| now - at >= REBIND_GAP) {
            let _ = state.rebind(now);
        }
        state.receive(now);
        state.expire(now);
        if stop {
            let handles: Vec<usize> = state.entries.keys().copied().collect();
            for handle in handles {
                state.close(handle, VarInt::from_u32(0), "", Reason::Stopped);
            }
        }
        state.drive(now);
        state.watch_writable();
        let accept = std::mem::take(&mut state.notify_accept);
        let datagrams = std::mem::take(&mut state.notify_datagrams);
        if stop {
            state.stopped = true;
            for entry in state.entries.values() {
                entry.slot.ready.notify_all();
            }
        }
        drop(state);
        if accept || stop {
            shared.accept_ready.notify_all();
        }
        if datagrams || stop {
            shared.datagram_ready.notify_all();
        }
        if stop {
            return;
        }
    }
}
