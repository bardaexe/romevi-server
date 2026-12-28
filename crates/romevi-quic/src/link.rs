// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the I/O thread sends and receives through: a real UDP socket, or an in-memory network
//! for tests that drops, reorders, duplicates and delays.

use std::{
    collections::{BinaryHeap, HashMap},
    io::{self, IoSliceMut},
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex, PoisonError, RwLock, RwLockReadGuard},
    time::{Duration, Instant},
};

use bytes::BytesMut;
use mio::{Interest, Registry, Token, Waker};

use crate::batching::Batching;
use crate::buffers::{ASKED_BUFFER, SocketBuffers};
use crate::config::MAX_UDP_PAYLOAD;

/// One outgoing UDP datagram, or several of `segment_size` each (segmentation offload).
pub(crate) struct Packet<'a> {
    pub(crate) destination: SocketAddr,
    pub(crate) source: Option<IpAddr>,
    pub(crate) ecn: Option<u8>,
    pub(crate) contents: &'a [u8],
    pub(crate) segment_size: Option<usize>,
}

/// One received UDP datagram.
pub(crate) struct Received {
    pub(crate) source: SocketAddr,
    pub(crate) destination: Option<IpAddr>,
    pub(crate) ecn: Option<u8>,
    pub(crate) data: BytesMut,
}

/// The socket under an endpoint. Any thread sends; one thread receives.
pub(crate) trait Link: Send + Sync {
    fn local_addr(&self) -> io::Result<SocketAddr>;
    /// Makes readiness (or a delivery) wake the I/O thread.
    fn register(&self, registry: &Registry, token: Token, waker: &Arc<Waker>) -> io::Result<()>;
    /// `WouldBlock` means "try again when writable"; any other error is a lost packet.
    fn send(&self, packet: &Packet<'_>) -> io::Result<()>;
    /// Appends what has arrived (at most about `limit` datagrams); true when nothing more is
    /// waiting.
    fn recv(&self, out: &mut Vec<Received>, limit: usize) -> io::Result<bool>;
    /// Datagrams one `send` may carry (segmentation offload).
    fn max_segments(&self) -> usize {
        1
    }
    /// The network may fragment our packets, so path MTU discovery must stay off.
    fn may_fragment(&self) -> bool {
        false
    }
    /// When the next delayed delivery is due (in-memory link only).
    fn next_delivery(&self) -> Option<Instant> {
        None
    }
    /// Takes a new local address (a new socket); the old one is dropped.
    fn rebind(&self, registry: &Registry, token: Token) -> io::Result<()>;

    /// The buffers the system gave the socket; none for a link without one.
    fn buffers(&self) -> Option<SocketBuffers> {
        None
    }
    /// Whether the I/O thread wants to hear that the socket became writable: only while a
    /// send waits for room. A link with no readiness of its own has nothing to do.
    fn watch_writable(&self, _registry: &Registry, _token: Token, _on: bool) -> io::Result<()> {
        Ok(())
    }
}

/// A real UDP socket: mio for readiness, quinn-udp for ECN, packet info and offload.
pub(crate) struct UdpLink {
    /// Read to send and to receive, side by side; written only when the socket is replaced or
    /// registered for something else.
    bound: RwLock<Bound>,
    /// Room for what one receive call takes.
    buffers: Mutex<Vec<u8>>,
    slot: usize,
    /// Off once the system refused a batched send; kept when the socket is made anew.
    batching: Batching,
}

/// The socket and what goes with it.
struct Bound {
    socket: mio::net::UdpSocket,
    state: quinn_udp::UdpSocketState,
    /// The room the system gave the socket, read back after asking for [`ASKED_BUFFER`].
    given: SocketBuffers,
    /// Registered for writability as well as reads. Only while a send is blocked: a UDP socket
    /// is almost always writable, and on Windows mio reports it so on every poll, which would
    /// keep the I/O thread from ever sleeping.
    writable: bool,
}

/// What the socket is registered for.
pub(crate) fn interest(writable: bool) -> Interest {
    if writable {
        Interest::READABLE | Interest::WRITABLE
    } else {
        Interest::READABLE
    }
}

/// The smallest receive slot: room for the largest datagram UDP can carry (64 KiB).
pub(crate) const MIN_RECEIVE_SLOT: usize = 64 * 1024;
/// The port after which a memory network hands out fresh ports.
const FIRST_MEMORY_PORT: u16 = 40_000;
/// The lowest port a memory network hands out once its ports wrap: the well-known ports
/// below it are skipped.
const LOWEST_MEMORY_PORT: u16 = 1024;
/// Datagrams a memory link takes in one receive call.
const MEMORY_SEGMENTS: usize = 10;
/// splitmix64's increment (the golden ratio's 64-bit fraction), also mixed into the seed.
const SPLITMIX_GAMMA: u64 = 0x9e37_79b9_7f4a_7c15;
/// splitmix64's first multiplier.
const SPLITMIX_FIRST: u64 = 0xbf58_476d_1ce4_e5b9;
/// splitmix64's second multiplier.
const SPLITMIX_SECOND: u64 = 0x94d0_49bb_1331_11eb;
/// The bits of an `f64`'s significand: a draw keeps this many of its top bits.
const F64_SIGNIFICAND_BITS: u32 = 53;

impl Bound {
    fn new(address: SocketAddr) -> io::Result<Self> {
        let socket = std::net::UdpSocket::bind(address)?;
        let state = quinn_udp::UdpSocketState::new((&socket).into())?;
        // Best effort: a busy server and a fast download both want room in the kernel. What
        // the system gave is read back, for the server to report.
        let _ = state.set_recv_buffer_size((&socket).into(), ASKED_BUFFER);
        let _ = state.set_send_buffer_size((&socket).into(), ASKED_BUFFER);
        let given = SocketBuffers::read(&state, &socket);
        Ok(Self {
            socket: mio::net::UdpSocket::from_std(socket),
            state,
            given,
            writable: false,
        })
    }
}

impl UdpLink {
    pub(crate) fn bind(address: SocketAddr) -> io::Result<Self> {
        let bound = Bound::new(address)?;
        let slot = usize::from(MAX_UDP_PAYLOAD) * bound.state.gro_segments().max(1);
        let slot = slot.max(MIN_RECEIVE_SLOT);
        Ok(Self {
            bound: RwLock::new(bound),
            buffers: Mutex::new(vec![0; slot * quinn_udp::BATCH_SIZE]),
            slot,
            batching: Batching::default(),
        })
    }

    fn bound(&self) -> RwLockReadGuard<'_, Bound> {
        self.bound.read().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Link for UdpLink {
    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.bound().socket.local_addr()
    }

    fn register(&self, registry: &Registry, token: Token, _waker: &Arc<Waker>) -> io::Result<()> {
        let mut bound = self.bound.write().unwrap_or_else(PoisonError::into_inner);
        let interest = interest(bound.writable);
        registry.register(&mut bound.socket, token, interest)
    }

    fn send(&self, packet: &Packet<'_>) -> io::Result<()> {
        let bound = self.bound();
        let (socket, state) = (&bound.socket, &bound.state);
        self.batching.send(packet, |packet| {
            let transmit = quinn_udp::Transmit {
                destination: packet.destination,
                ecn: packet.ecn.and_then(quinn_udp::EcnCodepoint::from_bits),
                contents: packet.contents,
                segment_size: packet.segment_size,
                src_ip: packet.source,
            };
            socket.try_io(|| state.try_send(socket.into(), &transmit))
        })
    }

    fn recv(&self, out: &mut Vec<Received>, limit: usize) -> io::Result<bool> {
        let bound = self.bound();
        let (socket, state) = (&bound.socket, &bound.state);
        let mut buffers = self.buffers.lock().unwrap_or_else(PoisonError::into_inner);
        let mut received = 0;
        while received < limit {
            let mut meta = [quinn_udp::RecvMeta::default(); quinn_udp::BATCH_SIZE];
            let mut slices: Vec<IoSliceMut<'_>> =
                buffers.chunks_mut(self.slot).map(IoSliceMut::new).collect();
            match socket.try_io(|| state.recv(socket.into(), &mut slices, &mut meta)) {
                Ok(count) => {
                    for (meta, slice) in meta.iter().zip(slices.iter()).take(count) {
                        let stride = meta.stride.max(1);
                        for datagram in slice[..meta.len].chunks(stride) {
                            out.push(Received {
                                source: meta.addr,
                                destination: meta.dst_ip,
                                ecn: meta.ecn.map(|ecn| ecn as u8),
                                data: BytesMut::from(datagram),
                            });
                            received += 1;
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(true),
                // Windows reports an ICMP "port unreachable" for an earlier send as a failed
                // receive; a datagram too big for the buffer likewise. Neither ends the socket.
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::ConnectionReset | io::ErrorKind::Interrupted
                    ) || quinn_udp::is_msg_size_err(&error) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(false)
    }

    fn max_segments(&self) -> usize {
        match self.batching.is_off() {
            true => 1,
            false => self.bound().state.max_gso_segments().max(1),
        }
    }

    fn may_fragment(&self) -> bool {
        self.bound().state.may_fragment()
    }

    fn buffers(&self) -> Option<SocketBuffers> {
        Some(self.bound().given)
    }

    fn rebind(&self, registry: &Registry, token: Token) -> io::Result<()> {
        let old = self.local_addr()?;
        let mut fresh = Bound::new(SocketAddr::new(old.ip(), 0))?;
        let interest = interest(fresh.writable);
        registry.register(&mut fresh.socket, token, interest)?;
        let mut bound = self.bound.write().unwrap_or_else(PoisonError::into_inner);
        let _ = registry.deregister(&mut bound.socket);
        *bound = fresh;
        Ok(())
    }

    fn watch_writable(&self, registry: &Registry, token: Token, on: bool) -> io::Result<()> {
        // Asked on every pass of the I/O thread, and almost always as it is already.
        if self.bound().writable == on {
            return Ok(());
        }
        let mut bound = self.bound.write().unwrap_or_else(PoisonError::into_inner);
        registry.reregister(&mut bound.socket, token, interest(on))?;
        bound.writable = on;
        Ok(())
    }
}

/// How the in-memory network treats each datagram.
#[derive(Clone, Copy, Debug)]
pub struct Conditions {
    /// Chance that a datagram is lost, 0.0 to 1.0.
    pub loss: f64,
    /// Chance that a datagram arrives twice.
    pub duplicate: f64,
    /// Chance that a datagram is held back by up to `jitter` more, so later ones overtake it.
    pub reorder: f64,
    /// Every datagram's delay.
    pub delay: Duration,
    /// The most extra delay of a reordered datagram.
    pub jitter: Duration,
    /// Datagrams larger than this are dropped (a path MTU).
    pub mtu: usize,
}

impl Default for Conditions {
    /// A perfect network.
    fn default() -> Self {
        Self {
            loss: 0.0,
            duplicate: 0.0,
            reorder: 0.0,
            delay: Duration::ZERO,
            jitter: Duration::ZERO,
            mtu: usize::from(MAX_UDP_PAYLOAD),
        }
    }
}

/// Counters of the in-memory network.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Traffic {
    /// Datagrams handed to the network.
    pub sent: u64,
    /// Datagrams it dropped (loss, size, unknown address).
    pub dropped: u64,
    /// Extra copies it made.
    pub duplicated: u64,
}

/// An in-memory network for tests: endpoints made with
/// [`Endpoint::server_on`](crate::Endpoint::server_on) and
/// [`Endpoint::client_on`](crate::Endpoint::client_on) exchange datagrams through it. A seed
/// makes its loss decisions repeatable.
#[derive(Clone)]
pub struct MemoryNetwork {
    inner: Arc<Mutex<Network>>,
    /// Woken on every delivery, for [`crate::MemorySocket`]s waiting to receive.
    pub(crate) arrived: Arc<std::sync::Condvar>,
}

pub(crate) struct Network {
    conditions: Conditions,
    random: u64,
    next_port: u16,
    pub(crate) nodes: HashMap<SocketAddr, Node>,
    traffic: Traffic,
    /// Datagrams handed to the network, by sender.
    sent_by: HashMap<SocketAddr, u64>,
    order: u64,
}

#[derive(Default)]
pub(crate) struct Node {
    waker: Option<Arc<Waker>>,
    pub(crate) queue: BinaryHeap<Delivery>,
}

pub(crate) struct Delivery {
    pub(crate) due: Instant,
    order: u64,
    pub(crate) source: SocketAddr,
    pub(crate) data: Vec<u8>,
}

impl PartialEq for Delivery {
    fn eq(&self, other: &Self) -> bool {
        (self.due, self.order) == (other.due, other.order)
    }
}

impl Eq for Delivery {}

impl PartialOrd for Delivery {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Delivery {
    /// Reversed: the heap's top is the earliest delivery.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (other.due, other.order).cmp(&(self.due, self.order))
    }
}

impl MemoryNetwork {
    /// A perfect network whose later loss decisions follow `seed`.
    pub fn new(seed: u64) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Network {
                conditions: Conditions::default(),
                random: seed ^ SPLITMIX_GAMMA,
                next_port: FIRST_MEMORY_PORT,
                nodes: HashMap::new(),
                traffic: Traffic::default(),
                sent_by: HashMap::new(),
                order: 0,
            })),
            arrived: Arc::new(std::sync::Condvar::new()),
        }
    }

    /// Changes how datagrams are treated from now on.
    pub fn set_conditions(&self, conditions: Conditions) {
        self.lock().conditions = conditions;
    }

    /// The counters so far.
    pub fn traffic(&self) -> Traffic {
        self.lock().traffic
    }

    /// Datagrams `address` handed to the network so far.
    pub fn sent_from(&self, address: SocketAddr) -> u64 {
        self.lock().sent_by.get(&address).copied().unwrap_or(0)
    }

    /// A link at a fresh address on 10.0.0.0/8 (`port` 0) or at the given one.
    pub fn link(&self, address: SocketAddr) -> MemoryLink {
        let address = self.lock().claim(address);
        MemoryLink {
            network: self.clone(),
            address: Mutex::new(address),
        }
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, Network> {
        self.inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }
}

impl Network {
    pub(crate) fn claim(&mut self, mut address: SocketAddr) -> SocketAddr {
        if address.port() == 0 {
            loop {
                self.next_port = self.next_port.wrapping_add(1).max(LOWEST_MEMORY_PORT);
                address.set_port(self.next_port);
                if !self.nodes.contains_key(&address) {
                    break;
                }
            }
        }
        self.nodes.entry(address).or_default();
        address
    }

    /// splitmix64 mapped to [0, 1).
    fn chance(&mut self) -> f64 {
        self.random = self.random.wrapping_add(SPLITMIX_GAMMA);
        let mut z = self.random;
        z = (z ^ (z >> 30)).wrapping_mul(SPLITMIX_FIRST);
        z = (z ^ (z >> 27)).wrapping_mul(SPLITMIX_SECOND);
        z ^= z >> 31;
        (z >> (u64::BITS - F64_SIGNIFICAND_BITS)) as f64 / (1u64 << F64_SIGNIFICAND_BITS) as f64
    }

    pub(crate) fn deliver(&mut self, source: SocketAddr, destination: SocketAddr, data: &[u8]) {
        self.traffic.sent += 1;
        *self.sent_by.entry(source).or_default() += 1;
        let conditions = self.conditions;
        if data.len() > conditions.mtu
            || !self.nodes.contains_key(&destination)
            || self.chance() < conditions.loss
        {
            self.traffic.dropped += 1;
            return;
        }
        let copies = if self.chance() < conditions.duplicate {
            self.traffic.duplicated += 1;
            2
        } else {
            1
        };
        let now = Instant::now();
        for _ in 0..copies {
            let mut due = now + conditions.delay;
            if self.chance() < conditions.reorder {
                due += conditions.jitter.mul_f64(self.chance());
            }
            self.order += 1;
            let order = self.order;
            let node = self.nodes.get_mut(&destination).expect("checked above");
            node.queue.push(Delivery {
                due,
                order,
                source,
                data: data.to_vec(),
            });
            if let Some(waker) = &node.waker {
                let _ = waker.wake();
            }
        }
    }
}

/// One address on a [`MemoryNetwork`]. Give it to an endpoint constructor.
pub struct MemoryLink {
    network: MemoryNetwork,
    /// Changes when it is rebound.
    address: Mutex<SocketAddr>,
}

impl MemoryLink {
    /// This link's address.
    pub fn address(&self) -> SocketAddr {
        *self.address.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for MemoryLink {
    fn drop(&mut self) {
        let address = self.address();
        self.network.lock().nodes.remove(&address);
    }
}

impl Link for MemoryLink {
    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(self.address())
    }

    fn register(&self, _: &Registry, _: Token, waker: &Arc<Waker>) -> io::Result<()> {
        let address = self.address();
        let mut network = self.network.lock();
        network.nodes.entry(address).or_default().waker = Some(waker.clone());
        Ok(())
    }

    fn send(&self, packet: &Packet<'_>) -> io::Result<()> {
        let address = self.address();
        let mut network = self.network.lock();
        let size = packet.segment_size.unwrap_or(packet.contents.len()).max(1);
        for datagram in packet.contents.chunks(size) {
            network.deliver(address, packet.destination, datagram);
        }
        drop(network);
        self.network.arrived.notify_all();
        Ok(())
    }

    fn recv(&self, out: &mut Vec<Received>, limit: usize) -> io::Result<bool> {
        let address = self.address();
        let mut network = self.network.lock();
        let Some(node) = network.nodes.get_mut(&address) else {
            return Ok(true);
        };
        let now = Instant::now();
        let mut taken = 0;
        while taken < limit && node.queue.peek().is_some_and(|next| next.due <= now) {
            let delivery = node.queue.pop().expect("peeked");
            out.push(Received {
                source: delivery.source,
                destination: Some(address.ip()),
                ecn: None,
                data: BytesMut::from(&delivery.data[..]),
            });
            taken += 1;
        }
        Ok(taken < limit)
    }

    fn max_segments(&self) -> usize {
        MEMORY_SEGMENTS
    }

    fn next_delivery(&self) -> Option<Instant> {
        let address = self.address();
        let network = self.network.lock();
        network
            .nodes
            .get(&address)
            .and_then(|node| node.queue.peek().map(|next| next.due))
    }

    fn rebind(&self, _: &Registry, _: Token) -> io::Result<()> {
        let old = self.address();
        let mut network = self.network.lock();
        let node = network.nodes.remove(&old).unwrap_or_default();
        let fresh = network.claim(SocketAddr::new(old.ip(), 0));
        // Datagrams already on their way to the old address are lost, as on a real network.
        network.nodes.insert(
            fresh,
            Node {
                waker: node.waker,
                queue: BinaryHeap::new(),
            },
        );
        drop(network);
        *self.address.lock().unwrap_or_else(PoisonError::into_inner) = fresh;
        Ok(())
    }
}
