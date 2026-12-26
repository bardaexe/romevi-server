// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the I/O thread and the handles share: the endpoint's state behind its mutex, each
//! connection's entry and slot, and the commands handles leave for the thread.

use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    io,
    net::{IpAddr, SocketAddr},
    sync::{
        Arc, Condvar, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use bytes::Bytes;
use mio::{Registry, Waker};
use quinn_proto::{StreamId, VarInt};

use crate::{
    config::Config,
    connection::{Handle, Reason},
    link::{Link, Received},
    meter::Meter,
    trust::{Fingerprint, Seen},
};

use super::lock;

pub(crate) struct Shared {
    pub(super) state: Mutex<State>,
    pub(super) waker: Arc<Waker>,
    pub(super) wake_pending: AtomicBool,
    pub(super) commands: Mutex<Vec<Command>>,
    pub(super) accept_ready: Condvar,
    pub(super) datagram_ready: Condvar,
    /// A datagram beside QUIC arrived (a STUN answer).
    pub(super) beside_ready: Condvar,
    /// The I/O thread's working time: from taking the state's lock to going to sleep.
    pub(super) work: Meter,
    /// The threads that take the connections' datagrams, once they were started.
    #[cfg(feature = "server")]
    pub(super) lanes: OnceLock<super::lanes::Lanes>,
}

pub(super) enum Command {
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
    pub(super) fn new(handle: usize) -> Arc<Self> {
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
    pub(super) slot: Arc<Slot>,
    pub(super) handle: Weak<Handle>,
    pub(super) connected: bool,
    pub(super) seen: Option<Arc<Mutex<Seen>>>,
    pub(super) counted_ip: Option<IpAddr>,
    pub(super) timer: Option<Instant>,
    pub(super) dirty: bool,
    pub(super) queued_datagrams: bool,
    /// Its place on the lanes ([`super::Endpoint::serve_datagrams`]).
    #[cfg(feature = "server")]
    pub(super) served: super::lanes::Served,
}

pub(super) struct Blocked {
    pub(super) data: Vec<u8>,
    pub(super) destination: SocketAddr,
    pub(super) source: Option<IpAddr>,
    pub(super) ecn: Option<u8>,
    pub(super) segment_size: Option<usize>,
}

pub(crate) struct State {
    pub(super) endpoint: quinn_proto::Endpoint,
    pub(super) link: Box<dyn Link>,
    pub(super) registry: Registry,
    pub(super) config: Config,
    pub(super) server: bool,
    pub(super) entries: HashMap<usize, Entry>,
    pub(super) timers: BTreeSet<(Instant, usize)>,
    pub(super) dirty: Vec<usize>,
    pub(super) starved: Vec<usize>,
    pub(super) accepted: VecDeque<usize>,
    /// What the connections brought, for [`super::Endpoint::arrival`].
    pub(super) arrivals: VecDeque<super::arrivals::Arrived>,
    /// Connections and streams are queued as arrivals, not for `accept` and `accept_bi`.
    pub(super) by_arrival: bool,
    pub(super) datagrams: VecDeque<usize>,
    /// The connections waiting for each lane.
    #[cfg(feature = "server")]
    pub(super) lanes: Vec<super::lanes::Queue>,
    /// The lane a connection that comes in now goes to.
    #[cfg(feature = "server")]
    pub(super) first_lane: usize,
    pub(super) per_ip: HashMap<IpAddr, super::per_ip::PerIp>,
    pub(super) blocked: Option<Blocked>,
    /// The last pass stopped reading before the socket was empty (or failed): read again after
    /// this long.
    pub(super) unread: Option<Duration>,

    pub(super) closing: bool,
    pub(super) stopped: bool,
    pub(super) rebind_due: bool,
    pub(super) last_rebind: Option<Instant>,
    /// An application thread changed a connection: the I/O thread must run.
    pub(super) wake: bool,
    pub(super) notify_accept: bool,
    pub(super) notify_datagrams: bool,
    pub(super) transmit: Vec<u8>,
    pub(super) received: Vec<Received>,
    /// Datagrams beside QUIC (STUN answers) not read yet, with their senders; the oldest are
    /// dropped past [`super::BESIDE_KEPT`].
    pub(super) beside: VecDeque<(SocketAddr, Vec<u8>)>,
    pub(super) notify_beside: bool,
    /// Link addresses (relays) that may reach QUIC whatever [`crate::Direct`] says.
    pub(super) direct_peers: HashSet<SocketAddr>,
    /// Datagrams from the internet dropped because only local players connect directly.
    pub(super) strangers_dropped: u64,
    /// Connection attempts refused for the limits per address ([`crate::Limits::connections_per_ip`]
    /// and [`crate::Limits::handshakes_per_ip`]), since the endpoint started.
    pub(super) refused_per_ip: u64,
    /// Relays' tunnels (either side).
    #[cfg(feature = "server")]
    pub(super) tunnels: super::tunnel::Tunnels,
}

impl Shared {
    pub(super) fn wake(&self) {
        if !self.wake_pending.swap(true, Ordering::AcqRel) {
            let _ = self.waker.wake();
        }
    }

    pub(super) fn command(&self, command: Command) {
        lock(&self.commands).push(command);
        // A stop must always reach the thread, even with a wake already pending.
        let _ = self.waker.wake();
    }
}

impl Entry {
    pub(super) fn new(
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
            #[cfg(feature = "server")]
            served: super::lanes::Served::default(),
        }
    }
}

impl Entry {
    /// Whether the connection came in (a peer dialled this server), not dialled out from it
    /// (a game server's link to its relay): only one that came in is an arrival.
    pub(super) fn came_in(&self) -> bool {
        self.seen.is_none()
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

    pub(super) fn mark(&mut self, handle: usize) {
        if let Some(entry) = self.entries.get_mut(&handle)
            && !entry.dirty
        {
            entry.dirty = true;
            self.dirty.push(handle);
        }
    }

    pub(super) fn close(&mut self, handle: usize, code: VarInt, reason: &str, why: Reason) {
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

    pub(super) fn remove(&mut self, handle: usize) {
        let Some(entry) = self.entries.remove(&handle) else {
            return;
        };
        if let Some(at) = entry.timer {
            self.timers.remove(&(at, handle));
        }
        if let Some(ip) = entry.counted_ip {
            self.forget_ip(ip);
        }
        if self.by_arrival && entry.connected && entry.came_in() {
            self.arrivals
                .push_back(super::arrivals::Arrived::Closed(entry.slot.id));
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
