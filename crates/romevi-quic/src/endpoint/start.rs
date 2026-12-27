// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Making an endpoint and its I/O thread, and the thread's loop.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    io,
    net::SocketAddr,
    sync::{
        Arc, Condvar,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Instant,
};

use mio::{Events, Poll, Waker};
use quinn_proto::{
    EndpointConfig, ValidationTokenConfig, VarInt, crypto::rustls::QuicServerConfig,
};

use crate::{
    config::{Config, MAX_UDP_PAYLOAD},
    connection::Reason,
    identity::Identity,
    link::{Link, MemoryLink, UdpLink},
    plain_link::PlainLink,
};

use super::address::local_toward;
use super::drive::Worker;
use super::lane::Lane;
use super::order::{Ordered, Rank};
use super::socket::Reading;
use super::state::{Command, Routing, Shared};
use super::{Endpoint, LINK, Owner, POLL_EVENTS, REBIND_GAP, TRANSMIT_DATAGRAMS, WAKE};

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

    /// A client whose socket matches the server's address family: on the loopback for a server
    /// on this PC (a socket there is never offered to the firewall), on every address otherwise.
    pub fn client_for(server: SocketAddr, config: Config) -> io::Result<Self> {
        Self::client(local_toward(server), config)
    }

    /// [`Endpoint::client_for`] on a plain UDP socket, without the tuning of the usual one
    /// (batched sends, ECN, packet info, path MTU discovery): for a network that loses the
    /// tuned socket's packets.
    pub fn client_plain_for(server: SocketAddr, config: Config) -> io::Result<Self> {
        let link = PlainLink::bind(local_toward(server))?;
        Self::start(Box::new(link), None, config)
    }

    /// A client on an in-memory network (tests).
    pub fn client_on(link: MemoryLink, config: Config) -> io::Result<Self> {
        Self::start(Box::new(link), None, config)
    }

    pub(super) fn start(
        link: Box<dyn Link>,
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
        // Peers never clear the fixed bit of a packet to us, so a datagram without it is one
        // beside QUIC (`crate::stun`).
        endpoint_config.grease_quic_bit(false);
        let server_config = server_config(identity, &config)?;
        let endpoint = quinn_proto::Endpoint::new(
            Arc::new(endpoint_config),
            server_config,
            !link.may_fragment(),
            None,
        );
        let shared = Arc::new(Shared {
            link: Arc::from(link),
            registry,
            waker,
            wake_pending: AtomicBool::new(false),
            commands: Ordered::new(Rank::Small, Vec::new()),
            accept_ready: Condvar::new(),
            datagram_ready: Condvar::new(),
            beside_ready: Condvar::new(),
            own: Lane::default(),
            #[cfg(feature = "server")]
            lanes: std::sync::OnceLock::new(),
            blocked: Ordered::new(Rank::Small, Vec::new()),
            stopped: AtomicBool::new(false),
            #[cfg(feature = "server")]
            tunnelled: AtomicBool::new(false),
            rebind_due: AtomicBool::new(false),
            heard: AtomicU64::new(0),
            server: identity.is_some(),
            datagram_receive_buffer: config.datagram_receive_buffer,
            routing: Ordered::new(
                Rank::Routing,
                fresh_routing(endpoint, identity.is_some(), config),
            ),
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

    pub(super) fn shared(&self) -> &Arc<Shared> {
        &self.0.shared
    }
}

/// A server's QUIC configuration from its identity; none for a client.
fn server_config(
    identity: Option<&Identity>,
    config: &Config,
) -> io::Result<Option<Arc<quinn_proto::ServerConfig>>> {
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
    Ok(server_config)
}

/// The routing before anything happened.
fn fresh_routing(endpoint: quinn_proto::Endpoint, server: bool, config: Config) -> Routing {
    Routing {
        endpoint,
        server,
        connections: HashMap::new(),
        accepted: VecDeque::new(),
        arrivals: VecDeque::new(),
        by_arrival: false,
        datagrams: VecDeque::new(),
        per_ip: HashMap::new(),
        closing: false,
        answer: Vec::new(),
        beside: VecDeque::new(),
        direct_peers: HashSet::new(),
        strangers_dropped: 0,
        refused_per_ip: 0,
        first_lane: 0,
        #[cfg(feature = "server")]
        tunnels: super::tunnel::Tunnels::new(config.limits.max_connections),
        config,
    }
}

impl<'a> Worker<'a> {
    /// The thread of lane `lane` (none: the socket's).
    pub(super) fn new(shared: &'a Shared, lane: Option<usize>) -> Self {
        Self {
            shared,
            lane,
            buffer: Vec::with_capacity(usize::from(MAX_UDP_PAYLOAD) * TRANSMIT_DATAGRAMS),
        }
    }
}

/// The socket's thread.
fn run(shared: Arc<Shared>, mut poll: Poll) {
    let mut events = Events::with_capacity(POLL_EVENTS);
    let mut reading = Reading::default();
    let mut worker = Worker::new(&shared, None);
    let mut last_rebind: Option<Instant> = None;
    loop {
        let timeout = shared.timeout(&reading, Instant::now());
        if let Err(error) = poll.poll(&mut events, timeout)
            && error.kind() != io::ErrorKind::Interrupted
        {
            // Nothing sensible is left to do: every handle is let see the end.
            stop(&shared, None);
            return;
        }
        shared.wake_pending.store(false, Ordering::Release);
        let now = Instant::now();
        let commands = std::mem::take(&mut *shared.commands.lock());
        if apply(&shared, commands) {
            stop(&shared, Some(&mut worker));
            return;
        }
        shared.retry_blocked();
        let due = shared.rebind_due.load(Ordering::Acquire);
        if due && last_rebind.is_none_or(|at| now - at >= REBIND_GAP) {
            last_rebind = Some(now);
            let _ = shared.rebind();
        }
        shared.receive(&mut reading);
        shared.fire(&shared.own, now);
        serve_own(&shared, &mut worker);
        #[cfg(feature = "server")]
        shared.routing.lock().sweep_tunnels(now);
        shared.watch_writable();
        shared.own.work.worked(now, Instant::now());
    }
}

/// Serves everyone who waits for the socket's thread, once: who has more waits for the next
/// pass, so that the socket is read in between.
fn serve_own(shared: &Shared, worker: &mut Worker<'_>) {
    let waiting = shared.own.waiting.lock().len();
    for _ in 0..waiting {
        let Some(slot) = shared.own.next() else {
            return;
        };
        worker.serve(&slot);
    }
}

/// The endpoint ends: with a `worker` every connection is closed and its last packets are sent;
/// then everyone who waits for anything is woken.
fn stop(shared: &Shared, worker: Option<&mut Worker<'_>>) {
    shared.routing.lock().closing = true;
    let slots = shared.slots();
    if let Some(worker) = worker {
        for slot in &slots {
            if let Some(entry) = slot.entry.lock().as_mut() {
                entry.close(slot, VarInt::from_u32(0), "", Reason::Stopped);
            }
            worker.last_words(slot);
        }
    }
    shared.stopped.store(true, Ordering::Release);
    for slot in &slots {
        // With the entry's lock, so nobody is between looking and sleeping.
        let entry = slot.entry.lock();
        let _ = slot.closed.set(Reason::Stopped);
        slot.ready.notify_all();
        drop(entry);
    }
    drop(shared.routing.lock());
    shared.accept_ready.notify_all();
    shared.datagram_ready.notify_all();
    shared.beside_ready.notify_all();
    #[cfg(feature = "server")]
    shared.wake_every_lane();
}

/// Carries out the handles' commands; whether one asked the endpoint to stop.
fn apply(shared: &Shared, commands: Vec<Command>) -> bool {
    let mut stop = false;
    for command in commands {
        match command {
            Command::Release(slot) => {
                let reason = String::new();
                let why = Reason::Local { code: 0, reason };
                shared.close(&slot, VarInt::from_u32(0), "", why);
            }
            Command::Stop => stop = true,
        }
    }
    stop
}
