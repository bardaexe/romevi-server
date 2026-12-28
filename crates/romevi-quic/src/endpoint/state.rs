// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the endpoint's threads and the handles share: each connection behind its own lock, the
//! routing between them behind another, and the small queues that pass work on. Which is taken
//! before which is [`super::order`]'s; what holds for one connection whoever works on it is in
//! `docs/design/TRANSPORT.md`.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    io,
    net::{IpAddr, SocketAddr},
    sync::{
        Arc, Condvar, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    time::Instant,
};

use bytes::Bytes;
use mio::{Registry, Waker};
use quinn_proto::{ConnectionEvent, StreamId, VarInt};

use crate::{
    config::Config,
    connection::{Connection, Handle, Reason},
    link::{Link, Packet},
    trust::{Fingerprint, Seen},
};

use super::Endpoint;
use super::lane::{Lane, Received};
use super::order::{Ordered, Rank};
use super::turn::Turn;

/// The packets a connection's inbox holds. More than the socket's thread reads in one pass, so
/// an endpoint without lanes never fills it; past it the newest are dropped, and QUIC does as it
/// does on a full network.
const INBOX_PACKETS: usize = 512;

pub(crate) struct Shared {
    pub(super) link: Arc<dyn Link>,
    pub(super) registry: Registry,
    pub(super) routing: Ordered<Routing>,
    pub(super) waker: Arc<Waker>,
    pub(super) wake_pending: AtomicBool,
    pub(super) commands: Ordered<Vec<Command>>,
    /// Waited for with the routing's lock: a connection or stream came in, a connection went.
    pub(super) accept_ready: Condvar,
    /// The same: a connection has a datagram, where no lanes serve.
    pub(super) datagram_ready: Condvar,
    /// The same: a datagram beside QUIC arrived (a STUN answer).
    pub(super) beside_ready: Condvar,
    /// What the socket's own thread serves: everything while there are no lanes.
    pub(super) own: Lane,
    /// The threads that serve the connections that came in, once they were started.
    #[cfg(feature = "server")]
    pub(super) lanes: OnceLock<super::lanes::Lanes>,
    /// The connections whose packet the socket had no room for.
    pub(super) blocked: Ordered<Vec<Arc<Slot>>>,
    pub(super) stopped: AtomicBool,
    /// A tunnel to a relay was opened at least once.
    #[cfg(feature = "server")]
    pub(super) tunnelled: AtomicBool,
    /// A client's network changed: its socket is to be made anew.
    pub(super) rebind_due: AtomicBool,
    /// Datagrams taken off the socket since the endpoint started, whatever they were.
    pub(super) heard: AtomicU64,
    pub(super) server: bool,
    /// The bytes of datagrams kept for a connection until a lane takes them.
    pub(super) datagram_receive_buffer: usize,
}

pub(super) enum Command {
    /// The last handle of a connection was dropped: close it with code 0.
    Release(Arc<Slot>),
    Stop,
}

/// One connection, as every thread shares it.
pub(crate) struct Slot {
    pub(crate) handle: usize,
    /// A number no other connection of this process has: what [`Connection::id`] gives.
    pub(crate) id: u64,
    /// Whether the connection came in (a peer dialled this server), not dialled out from it
    /// (a game server's link to its relay): only one that came in is an arrival and is served by
    /// a lane.
    pub(super) came_in: bool,
    /// None once the connection is gone.
    pub(super) entry: Ordered<Option<Entry>>,
    /// Waited for with the entry's lock.
    pub(crate) ready: Condvar,
    pub(crate) closed: OnceLock<Reason>,
    pub(crate) key: OnceLock<Fingerprint>,
    /// The application's handle, while it has one.
    owner: Ordered<Weak<Handle>>,
    inbox: Ordered<Inbox>,
    pub(super) turn: Turn,
    /// The stream its lane writes by itself; out of here while the lane does.
    #[cfg(feature = "server")]
    pub(super) feed: Ordered<Option<super::feed::Fed>>,
    /// The lane it is queued in next.
    #[cfg_attr(not(feature = "server"), allow(dead_code))]
    pub(super) lane: AtomicUsize,
}

/// What came for a connection and was not looked at yet.
#[derive(Default)]
pub(super) struct Inbox {
    /// Packets, each with when it was read from the socket.
    pub(super) packets: VecDeque<(Instant, ConnectionEvent)>,
    /// Its timer is due.
    pub(super) due: bool,
}

/// A connection that is not gone.
pub(crate) struct Entry {
    pub(crate) conn: quinn_proto::Connection,
    pub(crate) incoming: VecDeque<StreamId>,
    pub(crate) acknowledged: HashSet<StreamId>,
    pub(super) connected: bool,
    pub(super) seen: Option<Arc<Mutex<Seen>>>,
    /// When its timer is due, and the lane that keeps it (none: the socket's thread).
    pub(super) timer: Option<(Instant, Option<usize>)>,
    /// It stands in the routing's queue of connections with datagrams (no lanes).
    pub(super) queued_datagrams: bool,
    /// Datagrams were found before the application accepted the connection: they still wait.
    pub(super) early_datagrams: bool,
    /// The datagrams a lane took from its packets and did not hand on yet.
    pub(super) received: Received,
    /// The packet the socket had no room for: it goes first.
    pub(super) unsent: Option<Unsent>,
    /// A handle changed it: it has something to send.
    touched: bool,
}

/// A packet that waits for room on the socket.
pub(super) struct Unsent {
    pub(super) data: Vec<u8>,
    pub(super) destination: SocketAddr,
    pub(super) source: Option<IpAddr>,
    pub(super) ecn: Option<u8>,
    pub(super) segment_size: Option<usize>,
}

impl Unsent {
    pub(super) fn packet(&self) -> Packet<'_> {
        Packet {
            destination: self.destination,
            source: self.source,
            ecn: self.ecn,
            contents: &self.data,
            segment_size: self.segment_size,
        }
    }
}

/// A connection as the routing knows it.
pub(super) struct Routed {
    pub(super) slot: Arc<Slot>,
    /// The address it counts toward the limits of.
    pub(super) counted_ip: Option<IpAddr>,
}

/// Which connection a packet belongs to, and what all connections share.
pub(super) struct Routing {
    pub(super) endpoint: quinn_proto::Endpoint,
    pub(super) config: Config,
    pub(super) server: bool,
    pub(super) connections: HashMap<usize, Routed>,
    pub(super) accepted: VecDeque<Arc<Slot>>,
    /// What the connections brought, for [`super::Endpoint::arrival`].
    pub(super) arrivals: VecDeque<super::arrivals::Arrived>,
    /// Connections and streams are queued as arrivals, not for `accept` and `accept_bi`.
    pub(super) by_arrival: bool,
    /// The connections that have datagrams, for [`super::Endpoint::recv_datagram`].
    pub(super) datagrams: VecDeque<Arc<Slot>>,
    pub(super) per_ip: HashMap<IpAddr, super::per_ip::PerIp>,
    pub(super) closing: bool,
    /// Room for what the endpoint itself answers (a Retry, a refusal).
    pub(super) answer: Vec<u8>,
    /// Datagrams beside QUIC (STUN answers) not read yet, with their senders; the oldest are
    /// dropped past [`super::BESIDE_KEPT`].
    pub(super) beside: VecDeque<(SocketAddr, Vec<u8>)>,
    /// Link addresses (relays) that may reach QUIC whatever [`crate::Direct`] says.
    pub(super) direct_peers: HashSet<SocketAddr>,
    /// Datagrams from the internet dropped because only local players connect directly.
    pub(super) strangers_dropped: u64,
    /// Connection attempts refused for the limits per address ([`crate::Limits::connections_per_ip`]
    /// and [`crate::Limits::handshakes_per_ip`]), since the endpoint started.
    pub(super) refused_per_ip: u64,
    /// The lane a connection that comes in now goes to.
    pub(super) first_lane: usize,
    /// Relays' tunnels (either side).
    #[cfg(feature = "server")]
    pub(super) tunnels: super::tunnel::Tunnels,
}

impl Shared {
    /// Wakes the socket's thread.
    pub(super) fn wake(&self) {
        if !self.wake_pending.swap(true, Ordering::AcqRel) {
            let _ = self.waker.wake();
        }
    }

    pub(super) fn command(&self, command: Command) {
        self.commands.lock().push(command);
        // A stop must always reach the thread, even with a wake already pending.
        let _ = self.waker.wake();
    }

    pub(super) fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    /// Every connection there is now.
    pub(super) fn slots(&self) -> Vec<Arc<Slot>> {
        let routing = self.routing.lock();
        let routed = routing.connections.values();
        routed.map(|routed| Arc::clone(&routed.slot)).collect()
    }

    /// Closes the connection, unless it is gone, and has its last packets sent.
    pub(super) fn close(&self, slot: &Arc<Slot>, code: VarInt, reason: &str, why: Reason) {
        let mut entry = slot.entry.lock();
        match entry.as_mut() {
            Some(entry) => entry.close(slot, code, reason, why),
            None => {
                let _ = slot.closed.set(why);
            }
        }
        slot.ready.notify_all();
        drop(entry);
        self.want(slot);
    }
}

impl Slot {
    /// A connection `handle`, given `conn`, in lane `lane`; `seen` when it was dialled.
    pub(super) fn new(
        handle: usize,
        conn: quinn_proto::Connection,
        seen: Option<Arc<Mutex<Seen>>>,
        lane: usize,
    ) -> Arc<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Arc::new(Self {
            handle,
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            came_in: seen.is_none(),
            entry: Ordered::new(Rank::Connection, Some(Entry::new(conn, seen))),
            ready: Condvar::new(),
            closed: OnceLock::new(),
            key: OnceLock::new(),
            owner: Ordered::new(Rank::Small, Weak::new()),
            inbox: Ordered::new(Rank::Small, Inbox::default()),
            turn: Turn::default(),
            #[cfg(feature = "server")]
            feed: Ordered::new(Rank::Small, None),
            lane: AtomicUsize::new(lane),
        })
    }

    /// Why nothing can be done with the connection any more.
    pub(crate) fn gone(&self) -> io::Error {
        self.closed.get().cloned().unwrap_or(Reason::Stopped).into()
    }

    /// A handle of the connection, when the application has one already. Dropped only while
    /// none of the endpoint's locks is held: it may be the last.
    pub(super) fn owned(&self) -> Option<Connection> {
        self.owner.lock().upgrade().map(Connection)
    }

    /// A handle of the connection, its first or one more.
    pub(super) fn adopt(self: &Arc<Self>, endpoint: &Endpoint) -> Connection {
        let mut owner = self.owner.lock();
        if let Some(handle) = owner.upgrade() {
            return Connection(handle);
        }
        let handle = Arc::new(Handle {
            endpoint: endpoint.clone(),
            slot: Arc::clone(self),
        });
        *owner = Arc::downgrade(&handle);
        Connection(handle)
    }

    /// Puts a packet read at `at` there.
    pub(super) fn post(&self, at: Instant, packet: ConnectionEvent) {
        let mut inbox = self.inbox.lock();
        if inbox.packets.len() < INBOX_PACKETS {
            inbox.packets.push_back((at, packet));
        }
    }

    /// Notes that its timer is due.
    pub(super) fn time(&self) {
        self.inbox.lock().due = true;
    }

    /// What came since it was last looked at.
    pub(super) fn opened(&self) -> Inbox {
        std::mem::take(&mut *self.inbox.lock())
    }
}

impl Entry {
    fn new(conn: quinn_proto::Connection, seen: Option<Arc<Mutex<Seen>>>) -> Self {
        Self {
            conn,
            incoming: VecDeque::new(),
            acknowledged: HashSet::new(),
            connected: false,
            seen,
            timer: None,
            queued_datagrams: false,
            early_datagrams: false,
            received: Received::default(),
            unsent: None,
            touched: false,
        }
    }

    /// A handle changed the connection: it is served soon.
    pub(crate) fn touch(&mut self) {
        self.touched = true;
    }

    /// Whether a handle changed it since this was last asked.
    pub(super) fn was_touched(&mut self) -> bool {
        std::mem::take(&mut self.touched)
    }

    /// Closes it with a code and a reason, `why` for this side's handles.
    pub(super) fn close(&mut self, slot: &Slot, code: VarInt, reason: &str, why: Reason) {
        let _ = slot.closed.set(why);
        if !self.conn.is_closed() {
            let reason = Bytes::copy_from_slice(reason.as_bytes());
            self.conn.close(Instant::now(), code, reason);
        }
    }
}

impl Routing {
    /// Forgets a connection that is gone. Under the hold in which quinn's endpoint is told so:
    /// it gives the handle to the next one.
    pub(super) fn forget(&mut self, slot: &Slot, connected: bool) {
        let Some(routed) = self.connections.remove(&slot.handle) else {
            return;
        };
        if let Some(ip) = routed.counted_ip {
            self.forget_ip(ip);
        }
        if self.by_arrival && connected && slot.came_in {
            self.arrivals
                .push_back(super::arrivals::Arrived::Closed(slot.id));
        }
    }
}
