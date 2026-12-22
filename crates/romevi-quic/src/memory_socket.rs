// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A plain datagram socket on a [`MemoryNetwork`], without QUIC: what a test's own forwarder or
//! stranger sends and receives through.

use std::{io, net::SocketAddr, sync::Arc, time::Instant};

use crate::link::MemoryNetwork;

/// One address on a [`MemoryNetwork`] that sends and receives raw datagrams. Clones share it;
/// the address is freed when the last clone is dropped.
#[derive(Clone)]
pub struct MemorySocket(Arc<Bound>);

struct Bound {
    network: MemoryNetwork,
    address: SocketAddr,
}

impl Drop for Bound {
    fn drop(&mut self) {
        self.network.lock().nodes.remove(&self.address);
    }
}

impl MemoryNetwork {
    /// A plain socket at a fresh address on 10.0.0.0/8 (`port` 0) or at the given one.
    pub fn socket(&self, address: SocketAddr) -> MemorySocket {
        let address = self.lock().claim(address);
        MemorySocket(Arc::new(Bound {
            network: self.clone(),
            address,
        }))
    }
}

impl MemorySocket {
    pub fn address(&self) -> SocketAddr {
        self.0.address
    }

    /// Sends one datagram, under the network's conditions.
    pub fn send_to(&self, destination: SocketAddr, datagram: &[u8]) {
        let network = &self.0.network;
        network
            .lock()
            .deliver(self.0.address, destination, datagram);
        network.arrived.notify_all();
    }

    /// The next datagram that arrived, with its sender, waiting until `deadline` at most.
    pub fn recv(&self, deadline: Option<Instant>) -> io::Result<(SocketAddr, Vec<u8>)> {
        let network = &self.0.network;
        let mut guard = network.lock();
        loop {
            let now = Instant::now();
            let node = guard
                .nodes
                .get_mut(&self.0.address)
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "the socket is gone"))?;
            let next_due = node.queue.peek().map(|next| next.due);
            if next_due.is_some_and(|due| due <= now) {
                let delivery = node.queue.pop().expect("peeked");
                return Ok((delivery.source, delivery.data));
            }
            let until = match (next_due, deadline) {
                (Some(due), Some(deadline)) => Some(due.min(deadline)),
                (due, deadline) => due.or(deadline),
            };
            if deadline.is_some_and(|deadline| now >= deadline) {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "deadline passed"));
            }
            guard = match until {
                Some(until) => {
                    let wait = until.saturating_duration_since(now);
                    network
                        .arrived
                        .wait_timeout(guard, wait)
                        .unwrap_or_else(|poison| poison.into_inner())
                        .0
                }
                None => network
                    .arrived
                    .wait(guard)
                    .unwrap_or_else(|poison| poison.into_inner()),
            };
        }
    }
}
