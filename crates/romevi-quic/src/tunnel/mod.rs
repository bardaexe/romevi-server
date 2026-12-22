// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The tunnel frame between a game server and a relay its owner hosts (link version 1).
//!
//! A relay forwards players' UDP datagrams to the game server unchanged, each wrapped in one
//! frame: a datagram beside QUIC on the link's socket pair, sealed with ChaCha20-Poly1305 under
//! the direction's key, carrying the player's real address. The server's endpoint opens it and
//! hands the packet to QUIC as if it came from that address; what QUIC sends to a routed address
//! goes back the same way. The relay never takes part in the players' QUIC: it sees ciphertext
//! only, and players still pin the game server's key.
//!
//! ```text
//! 0     1   MARK (0x06)
//! 1     8   counter, big-endian (the nonce is 4 zero bytes and the counter; AAD bytes 0..9)
//! 9     …   sealed: flags (1), address (4 or 16), port (2), the packet as it was on the wire
//! last  16  tag
//! ```
//!
//! Pure: no socket and no clock. [`Window`] refuses replays; [`admissible`] says which player
//! addresses a server takes from a frame.

mod frame;
mod routes;
mod window;

#[cfg(test)]
mod tests;

use std::{fmt, net::SocketAddr};

pub use frame::{Opened, Refused, open, seal};
pub use routes::ROUTE_LIFETIME;
pub(crate) use routes::Routes;
pub use window::{WINDOW, Window};

/// The first byte of a frame: QUIC's long-header and fixed bits clear, so it is beside QUIC
/// (a knock is 0x05, STUN 0x00 and 0x01).
pub const MARK: u8 = 0x06;

/// The bytes of a direction's key.
pub const KEY_BYTES: usize = 32;

/// A frame's bytes beyond the packet when the player's address is IPv4: mark, counter, flags,
/// address, port and tag.
pub const OVERHEAD_V4: usize = 32;
/// The same for an IPv6 player.
pub const OVERHEAD_V6: usize = 44;

/// The bytes of a ping's id (a pong echoes the ping's payload whole).
pub const PING_ID_BYTES: usize = 8;

/// What a frame carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A player's QUIC packet (to the server), or one for a player (to the relay).
    Packet,
    /// The server asks the relay to answer: the path's size and round trip.
    Ping,
    /// The relay's answer to a ping, with the ping's payload.
    Pong,
}

/// One direction's key. Its bytes are cleared when it is dropped and never printed.
#[derive(Clone)]
pub struct Key([u8; KEY_BYTES]);

impl Key {
    pub fn new(bytes: [u8; KEY_BYTES]) -> Self {
        Self(bytes)
    }

    pub(crate) fn bytes(&self) -> &[u8; KEY_BYTES] {
        &self.0
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.0);
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(..)")
    }
}

/// A link's two keys: one for frames to the game server, one for frames to the players' side.
#[derive(Clone, Debug)]
pub struct Keys {
    pub to_server: Key,
    pub to_players: Key,
}

/// A frame to seal.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    pub kind: Kind,
    /// To the players' side only: the packet belongs to a connection whose handshake finished.
    pub verified: bool,
    /// The player's address (none for pings and pongs).
    pub player: Option<SocketAddr>,
    /// The QUIC packet as it is on the wire (a ping's id and padding).
    pub payload: &'a [u8],
}

/// A packet the relay side got from the server for a player.
#[derive(Clone, Copy, Debug)]
pub struct Delivered<'a> {
    pub player: SocketAddr,
    /// The packet belongs to a connection whose handshake finished.
    pub verified: bool,
    pub packet: &'a [u8],
}

/// What an endpoint's tunnel refused or dropped so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TunnelCounts {
    /// Frames that failed: a bad tag, a replay, unknown flags, a refused player address, a full
    /// route table.
    pub frames_refused: u64,
    /// QUIC datagrams that came straight from an address routed through a relay.
    pub routed_dropped: u64,
    /// Datagrams from the internet that a server taking only local players dropped.
    pub strangers_dropped: u64,
    /// Packets too large to wrap in a frame (path MTU probes), or that a full socket lost.
    pub unsent: u64,
}

/// The frame's overhead for a player at this address.
pub fn overhead(player: &SocketAddr) -> usize {
    if player.is_ipv4() {
        OVERHEAD_V4
    } else {
        OVERHEAD_V6
    }
}

/// Whether a server takes this player address from a frame: never unspecified, multicast,
/// broadcast or port 0, and loopback only when `loopback` (a development server's own relay).
/// Others would get the privileges of a local connection.
pub fn admissible(player: SocketAddr, loopback: bool) -> bool {
    let ip = player.ip().to_canonical();
    let broadcast = matches!(ip, std::net::IpAddr::V4(v4) if v4.is_broadcast());
    player.port() != 0
        && !ip.is_unspecified()
        && !ip.is_multicast()
        && !broadcast
        && (loopback || !ip.is_loopback())
}
