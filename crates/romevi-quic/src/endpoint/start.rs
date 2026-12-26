// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Making an endpoint and its I/O thread, and the thread's loop.

use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    io,
    net::SocketAddr,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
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
    meter::Meter,
};

use super::address::local_toward;
use super::state::{Command, Shared, State};
use super::{
    Endpoint, LINK, Owner, POLL_EVENTS, REBIND_GAP, RECEIVE_BATCH, TRANSMIT_DATAGRAMS, WAKE, lock,
};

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

    /// A client on an in-memory network (tests).
    pub fn client_on(link: MemoryLink, config: Config) -> io::Result<Self> {
        Self::start(Box::new(link), None, config)
    }

    pub(super) fn start(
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
        let state = fresh_state(endpoint, link, registry, identity.is_some(), config);
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            waker,
            wake_pending: AtomicBool::new(false),
            commands: Mutex::new(Vec::new()),
            accept_ready: Condvar::new(),
            datagram_ready: Condvar::new(),
            beside_ready: Condvar::new(),
            work: Meter::default(),
            #[cfg(feature = "server")]
            lanes: std::sync::OnceLock::new(),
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

/// The I/O thread's state before anything happened.
fn fresh_state(
    endpoint: quinn_proto::Endpoint,
    link: Box<dyn Link>,
    registry: mio::Registry,
    server: bool,
    config: Config,
) -> State {
    State {
        endpoint,
        link,
        registry,
        server,
        entries: HashMap::new(),
        timers: BTreeSet::new(),
        dirty: Vec::new(),
        starved: Vec::new(),
        accepted: VecDeque::new(),
        datagrams: VecDeque::new(),
        #[cfg(feature = "server")]
        lanes: Vec::new(),
        #[cfg(feature = "server")]
        first_lane: 0,
        per_ip: HashMap::new(),
        blocked: None,
        unread: None,
        closing: false,
        stopped: false,
        rebind_due: false,
        last_rebind: None,
        wake: false,
        notify_accept: false,
        arrivals: VecDeque::new(),
        by_arrival: false,
        notify_datagrams: false,
        transmit: Vec::with_capacity(usize::from(MAX_UDP_PAYLOAD) * TRANSMIT_DATAGRAMS),
        received: Vec::with_capacity(RECEIVE_BATCH),
        beside: VecDeque::new(),
        notify_beside: false,
        direct_peers: HashSet::new(),
        strangers_dropped: 0,
        refused_per_ip: 0,
        #[cfg(feature = "server")]
        tunnels: super::tunnel::Tunnels::new(config.limits.max_connections),
        config,
    }
}

pub(super) fn run(shared: Arc<Shared>, mut poll: Poll) {
    let mut events = Events::with_capacity(POLL_EVENTS);
    loop {
        let timeout = lock(&shared.state).timeout(Instant::now());
        if let Err(error) = poll.poll(&mut events, timeout)
            && error.kind() != io::ErrorKind::Interrupted
        {
            poll_failed(&shared);
            return;
        }
        shared.wake_pending.store(false, Ordering::Release);
        let writable = events
            .iter()
            .any(|event| event.token() == LINK && event.is_writable());
        let commands = std::mem::take(&mut *lock(&shared.commands));
        let mut state = lock(&shared.state);
        let now = Instant::now();
        let stop = apply(&mut state, commands);
        if writable || state.blocked.is_some() {
            state.retry_blocked();
        }
        if state.rebind_due && state.last_rebind.is_none_or(|at| now - at >= REBIND_GAP) {
            let _ = state.rebind(now);
        }
        state.receive(now);
        state.expire(now);
        #[cfg(feature = "server")]
        state.sweep_tunnels(now);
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
        let beside = std::mem::take(&mut state.notify_beside);
        #[cfg(feature = "server")]
        shared.wake_lanes(&mut state);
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
        #[cfg(feature = "server")]
        if stop {
            shared.wake_every_lane();
        }
        if beside || stop {
            shared.beside_ready.notify_all();
        }
        shared.work.worked(now, Instant::now());
        if stop {
            return;
        }
    }
}

/// The poll failed: nothing sensible is left to do, so every handle is let see the end.
fn poll_failed(shared: &Shared) {
    let mut state = lock(&shared.state);
    state.stopped = true;
    for entry in state.entries.values() {
        let _ = entry.slot.closed.set(Reason::Stopped);
        entry.slot.ready.notify_all();
    }
    drop(state);
    shared.accept_ready.notify_all();
    shared.datagram_ready.notify_all();
    shared.beside_ready.notify_all();
    #[cfg(feature = "server")]
    shared.wake_every_lane();
}

/// Carries out the handles' commands; whether one asked the endpoint to stop.
fn apply(state: &mut State, commands: Vec<Command>) -> bool {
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
    stop
}
