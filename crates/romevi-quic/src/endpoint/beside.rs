// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Datagrams beside QUIC on the endpoint's own socket: asking STUN servers which address a
//! router gives the socket outside, and knocking, so a router lets in someone about to connect.
//! Both must leave from the socket QUIC uses: a router ties what it lets in to the port it saw.

use std::{
    io,
    net::SocketAddr,
    time::{Duration, Instant},
};

use crate::{
    link::Packet,
    stun::{self, KNOCK, Transaction},
    trust::provider,
};

use super::{Endpoint, commands::wait_on, deadline_passed, lock};

/// How soon an unanswered STUN request is sent again (RFC 8489 section 6.2.1's first wait).
const STUN_AGAIN: Duration = Duration::from_millis(500);

impl Endpoint {
    /// Sends one datagram beside QUIC from this endpoint's socket. Its first byte must keep it
    /// beside QUIC ([`stun::is_beside_quic`]); anything else is refused.
    pub fn send_beside(&self, destination: SocketAddr, datagram: &[u8]) -> io::Result<()> {
        if !stun::is_beside_quic(datagram) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a datagram beside QUIC must not look like QUIC",
            ));
        }
        let packet = Packet {
            destination,
            source: None,
            ecn: None,
            contents: datagram,
            segment_size: None,
        };
        lock(&self.shared().state).send(&packet)
    }

    /// The next datagram beside QUIC that arrived (not a knock), with its sender, waiting until
    /// `deadline` at most.
    pub fn recv_beside(&self, deadline: Option<Instant>) -> io::Result<(SocketAddr, Vec<u8>)> {
        let shared = self.shared();
        let mut state = lock(&shared.state);
        loop {
            if let Some(datagram) = state.beside.pop_front() {
                return Ok(datagram);
            }
            if state.stopped {
                return Err(io::Error::new(
                    io::ErrorKind::NotConnected,
                    "the endpoint stopped",
                ));
            }
            state = wait_on(&shared.beside_ready, state, deadline)?;
        }
    }

    /// A knock on `destination`: this socket's router now lets that address and port in, so
    /// whoever is there can connect.
    pub fn knock(&self, destination: SocketAddr) -> io::Result<()> {
        self.send_beside(destination, KNOCK)
    }

    /// The address and port a router gives this socket outside, as the first of `servers` (STUN
    /// servers, of the socket's address family) to answer sees it, before `deadline`. The
    /// question goes to all of them, again every half second.
    pub fn outside(&self, servers: &[SocketAddr], deadline: Instant) -> io::Result<SocketAddr> {
        let family_v4 = self.local_addr()?.is_ipv4();
        let servers: Vec<SocketAddr> = servers
            .iter()
            .copied()
            .filter(|server| server.is_ipv4() == family_v4)
            .collect();
        if servers.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "no STUN server of this socket's address family",
            ));
        }
        let transaction = transaction()?;
        let request = stun::request(&transaction);
        loop {
            let now = Instant::now();
            if now >= deadline {
                return Err(deadline_passed());
            }
            for server in &servers {
                // A lost question is asked again; one server failing leaves the others.
                let _ = self.send_beside(*server, &request);
            }
            let wait_until = deadline.min(now + STUN_AGAIN);
            while let Ok((from, answer)) = self.recv_beside(Some(wait_until)) {
                if !servers.contains(&from) {
                    continue;
                }
                if let Some(outside) = stun::outside_address(&answer, &transaction) {
                    return Ok(outside);
                }
            }
        }
    }
}

/// A random STUN transaction id.
fn transaction() -> io::Result<Transaction> {
    let mut transaction = [0u8; stun::TRANSACTION_BYTES];
    provider()
        .secure_random
        .fill(&mut transaction)
        .map_err(|_| io::Error::other("no randomness for a STUN transaction"))?;
    Ok(transaction)
}
