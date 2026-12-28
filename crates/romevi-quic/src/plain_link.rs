// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A plain UDP socket: ordinary sends and receives with none of the socket tuning of
//! [`UdpLink`](crate::link::UdpLink) (no batched sends or receives, no ECN marks, no packet
//! info, no "don't fragment"). Some networks lose every packet of a tuned socket without an
//! error; a game whose first try heard nothing tries once more on this one.
//!
//! What it gives up: one datagram per send and per receive, no congestion marks, and path MTU
//! discovery stays off ([`Link::may_fragment`]), so packets stay at QUIC's first size.

use std::{
    io,
    net::SocketAddr,
    sync::{Arc, Mutex, PoisonError, RwLock, RwLockReadGuard},
};

use bytes::BytesMut;
use mio::{Registry, Token, Waker};

use crate::batching;
use crate::link::{Link, MIN_RECEIVE_SLOT, Packet, Received, interest};

/// An ordinary UDP socket under an endpoint.
pub(crate) struct PlainLink {
    /// Read to send and to receive; written only when the socket is replaced or registered
    /// for something else.
    bound: RwLock<Bound>,
    /// Room for one datagram of any size.
    buffer: Mutex<Vec<u8>>,
}

/// The socket and what it is registered for.
struct Bound {
    socket: mio::net::UdpSocket,
    /// Registered for writability as well as reads: only while a send waits for room.
    writable: bool,
}

impl Bound {
    fn new(address: SocketAddr) -> io::Result<Self> {
        let socket = std::net::UdpSocket::bind(address)?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket: mio::net::UdpSocket::from_std(socket),
            writable: false,
        })
    }
}

impl PlainLink {
    pub(crate) fn bind(address: SocketAddr) -> io::Result<Self> {
        Ok(Self {
            bound: RwLock::new(Bound::new(address)?),
            buffer: Mutex::new(vec![0; MIN_RECEIVE_SLOT]),
        })
    }

    fn bound(&self) -> RwLockReadGuard<'_, Bound> {
        self.bound.read().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Link for PlainLink {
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
        batching::singly(packet, |single| {
            bound
                .socket
                .send_to(single.contents, single.destination)
                .map(drop)
        })
    }

    fn recv(&self, out: &mut Vec<Received>, limit: usize) -> io::Result<bool> {
        let bound = self.bound();
        let mut buffer = self.buffer.lock().unwrap_or_else(PoisonError::into_inner);
        let mut received = 0;
        while received < limit {
            match bound.socket.recv_from(&mut buffer) {
                Ok((length, source)) => {
                    out.push(Received {
                        source,
                        destination: None,
                        ecn: None,
                        data: BytesMut::from(&buffer[..length]),
                    });
                    received += 1;
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(true),
                // As on the tuned socket: an ICMP "port unreachable" for an earlier send, or a
                // datagram too big for the buffer, does not end the socket.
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

    fn may_fragment(&self) -> bool {
        true
    }

    fn rebind(&self, registry: &Registry, token: Token) -> io::Result<()> {
        let old = self.local_addr()?;
        let mut fresh = Bound::new(SocketAddr::new(old.ip(), 0))?;
        registry.register(&mut fresh.socket, token, interest(fresh.writable))?;
        let mut bound = self.bound.write().unwrap_or_else(PoisonError::into_inner);
        let _ = registry.deregister(&mut bound.socket);
        *bound = fresh;
        Ok(())
    }

    fn watch_writable(&self, registry: &Registry, token: Token, on: bool) -> io::Result<()> {
        if self.bound().writable == on {
            return Ok(());
        }
        let mut bound = self.bound.write().unwrap_or_else(PoisonError::into_inner);
        registry.reregister(&mut bound.socket, token, interest(on))?;
        bound.writable = on;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    use std::time::Duration;

    /// The bytes of each datagram of the test batch.
    const SEGMENT: usize = 5;
    /// Datagrams in the test batch.
    const SEGMENTS: usize = 3;
    /// How long a test waits for a datagram on the loopback before it fails: generous, so a
    /// machine busy with other builds does not fail it. A datagram that came returns at once.
    const PATIENCE: Duration = Duration::from_secs(30);

    fn loopback() -> SocketAddr {
        SocketAddr::from((Ipv4Addr::LOCALHOST, 0))
    }

    fn packet(destination: SocketAddr, contents: &[u8], segment_size: Option<usize>) -> Packet<'_> {
        Packet {
            destination,
            source: None,
            ecn: None,
            contents,
            segment_size,
        }
    }

    /// A blocking socket on the loopback that hears what a link sends.
    fn listener() -> std::net::UdpSocket {
        let socket = std::net::UdpSocket::bind(loopback()).unwrap();
        socket.set_read_timeout(Some(PATIENCE)).unwrap();
        socket
    }

    fn heard(socket: &std::net::UdpSocket) -> Vec<u8> {
        let mut buffer = [0; MIN_RECEIVE_SLOT];
        let (length, _) = socket.recv_from(&mut buffer).expect("a datagram");
        buffer[..length].to_vec()
    }

    /// Waits on the link's readiness for the first datagram, then takes what came.
    fn received(link: &PlainLink) -> Vec<Received> {
        let mut poll = mio::Poll::new().unwrap();
        let waker = Arc::new(Waker::new(poll.registry(), Token(1)).unwrap());
        link.register(poll.registry(), Token(0), &waker).unwrap();
        let mut events = mio::Events::with_capacity(1);
        let mut out = Vec::new();
        while out.is_empty() {
            poll.poll(&mut events, Some(PATIENCE)).unwrap();
            assert!(!events.is_empty(), "nothing arrived");
            link.recv(&mut out, usize::MAX).unwrap();
        }
        out
    }

    #[test]
    fn a_datagram_each_way_arrives_whole() {
        let link = PlainLink::bind(loopback()).unwrap();
        let other = listener();
        let data = b"over plain udp";
        link.send(&packet(other.local_addr().unwrap(), data, None))
            .unwrap();
        assert_eq!(heard(&other), data);

        other
            .send_to(b"and back", link.local_addr().unwrap())
            .unwrap();
        let back = received(&link);
        assert_eq!(&back[0].data[..], b"and back");
        assert_eq!(back[0].source, other.local_addr().unwrap());
        assert_eq!((back[0].ecn, back[0].destination), (None, None));
    }

    #[test]
    fn a_batch_goes_out_as_that_many_datagrams() {
        let link = PlainLink::bind(loopback()).unwrap();
        let other = listener();
        let data: Vec<u8> = (0..(SEGMENT * SEGMENTS) as u8).collect();
        let destination = other.local_addr().unwrap();
        link.send(&packet(destination, &data, Some(SEGMENT)))
            .unwrap();
        for expected in data.chunks(SEGMENT) {
            assert_eq!(heard(&other), expected);
        }
    }

    #[test]
    fn it_never_batches_and_keeps_path_mtu_discovery_off() {
        let link = PlainLink::bind(loopback()).unwrap();
        assert_eq!(link.max_segments(), 1);
        assert!(link.may_fragment());
    }
}
