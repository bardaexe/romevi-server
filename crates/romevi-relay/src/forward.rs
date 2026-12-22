// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The two directions through the relay.
//!
//! - **Player → server** ([`Forward::from_player`]): the flow table admits the datagram, then
//!   the caller seals it to the server (`Endpoint::tunnel_send`).
//! - **Server → player** ([`Forward::to_player`], on the link endpoint's I/O thread): the inner
//!   packet goes out of the players' socket **only to an address that has a flow**, so the server
//!   cannot make the relay send to anyone who did not send first.

use crate::{
    flows::{FlowLimits, Flows},
    link::Stats,
};
use romevi_quic::tunnel::Delivered;
use std::{
    net::{SocketAddr, UdpSocket},
    sync::{Mutex, MutexGuard},
    time::Instant,
};

/// The flow table and the players' socket the server's packets leave by.
pub struct Forward {
    flows: Mutex<Flows>,
    players: UdpSocket,
}

impl Forward {
    /// Forwarding out of `players` (the players' socket) under `limits`.
    pub fn new(now: Instant, limits: FlowLimits, players: UdpSocket) -> Self {
        Self {
            flows: Mutex::new(Flows::new(now, limits)),
            players,
        }
    }

    fn flows(&self) -> MutexGuard<'_, Flows> {
        self.flows
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Whether a player's datagram goes on to the server.
    pub fn from_player(&self, now: Instant, from: SocketAddr, packet: &[u8]) -> bool {
        self.flows().admit(now, from, packet)
    }

    /// Sends the server's packet to its player if the player has a flow; whether it was sent.
    pub fn to_player(&self, now: Instant, delivered: &Delivered<'_>) -> bool {
        let reaches = self.flows().reply(
            now,
            delivered.player,
            delivered.verified,
            delivered.packet.len(),
        );
        // A full socket loses the packet, as any full socket does; QUIC sends it again.
        reaches
            && self
                .players
                .send_to(delivered.packet, delivered.player)
                .is_ok()
    }

    /// Ends idle flows.
    pub fn sweep(&self, now: Instant) {
        self.flows().sweep(now);
    }

    /// The counts for `STATS`.
    pub fn stats(&self) -> Stats {
        self.flows().stats()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quic_look::MIN_INITIAL;
    use std::time::Duration;

    /// A bound for a datagram on loopback to arrive: never a wait the test depends on.
    const WITHIN: Duration = Duration::from_secs(10);

    fn delivered<'a>(player: SocketAddr, verified: bool, packet: &'a [u8]) -> Delivered<'a> {
        Delivered {
            player,
            verified,
            packet,
        }
    }

    #[test]
    fn the_server_reaches_only_players_with_a_flow_and_with_exactly_its_bytes() {
        let now = Instant::now();
        let players = UdpSocket::bind("127.0.0.1:0").unwrap();
        let forward = Forward::new(now, FlowLimits::default(), players);
        let player = UdpSocket::bind("127.0.0.1:0").unwrap();
        player.set_read_timeout(Some(WITHIN)).unwrap();
        let address = player.local_addr().unwrap();
        let reply: Vec<u8> = (0..=255u8).collect();
        assert!(!forward.to_player(now, &delivered(address, true, &reply)));
        assert_eq!(forward.stats().bytes_to_players, 0);
        let mut first = vec![0u8; MIN_INITIAL];
        first[0] = 0xc0;
        first[1..5].copy_from_slice(&1u32.to_be_bytes());
        assert!(forward.from_player(now, address, &first));
        assert!(forward.to_player(now, &delivered(address, true, &reply)));
        let mut buffer = [0u8; 2048];
        let (read, _) = player.recv_from(&mut buffer).unwrap();
        assert_eq!(&buffer[..read], &reply[..]);
        let stats = forward.stats();
        assert_eq!((stats.flows, stats.verified), (1, 1));
        assert_eq!(stats.bytes_to_players, reply.len() as u64);
        assert_eq!(stats.bytes_to_server, MIN_INITIAL as u64);
    }
}
