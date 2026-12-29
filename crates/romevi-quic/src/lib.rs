// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! QUIC transport for ROME VI sessions.
//!
//! Built on `quinn-proto` (the sans-IO QUIC state machine) with `quinn-udp` sockets polled by
//! `mio`: no async runtime. Each [`Endpoint`] owns one UDP socket and one std thread
//! (`romevi-quic`) that drives every connection; application threads use blocking handles
//! ([`Connection`], [`Stream`]) with deadlines, like `TcpStream`.
//!
//! - TLS 1.3 through `rustls` with `aws-lc-rs`, ALPN [`ALPN`] (`romevi/1`), no SNI, no 0-RTT and
//!   no session tickets.
//! - The server's identity is an Ed25519 key ([`Identity`]); clients pin its [`Fingerprint`]
//!   ([`Trust::Key`]) or, on loopback addresses only, accept any key ([`Trust::Loopback`]).
//! - Unreliable datagrams (RFC 9221) beside the streams; close codes ([`Close`]); the reason a
//!   connection ended ([`Reason`]).
//! - `ROMEVI_KEYLOGFILE` writes TLS secrets for Wireshark ([`keylog`]).
//! - Datagrams beside QUIC on the same socket: STUN's question of which address a router gives
//!   the socket outside ([`Endpoint::outside`]), and knocks that open a router's way back
//!   ([`Endpoint::knock`], [`stun`]).
//! - With the `server` feature, the tunnel of a relay its owner hosts ([`tunnel`]): the server
//!   takes players' packets out of sealed frames and sends theirs back the same way
//!   ([`Endpoint::tunnel_open`]); the relay's side forwards them ([`Endpoint::tunnel_serve`]).
//!   [`Limits::direct`] keeps everyone else out.
//! - [`MemoryNetwork`] replaces the socket in tests with one that drops, reorders, duplicates and
//!   delays; a [`MemorySocket`] on it sends and receives plain datagrams.

mod batching;
mod buffers;
pub mod config;
mod congestion;
mod connection;
mod endpoint;
mod identity;
pub mod keylog;
mod link;
mod memory_socket;
mod meter;
mod network;
mod plain_link;
mod stream;
pub mod stun;
mod trust;
#[cfg(feature = "server")]
pub mod tunnel;

pub use buffers::{ASKED_BUFFER, SocketBuffers};
pub use bytes::Bytes;
pub use config::{ALPN, CONNECTIONS_PER_IP, Config, Direct, HANDSHAKES_PER_IP, Limits};
pub use connection::{Close, Connection, Reason};
pub use endpoint::{Arrival, Endpoint};
#[cfg(feature = "server")]
pub use endpoint::{Datagram, Feed, Feeder, LaneLoad};
pub use identity::{Identity, IdentityError};
pub use link::{Conditions, MemoryLink, MemoryNetwork, Traffic};
pub use memory_socket::MemorySocket;
pub use meter::{METER_WINDOW, Meter};
pub use network::Network;
pub use stream::Stream;
pub use trust::{BadFingerprint, Fingerprint, Trust};
