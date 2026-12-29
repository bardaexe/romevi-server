// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The transport's numbers: timeouts, windows, buffers and the server's limits.

use std::{path::PathBuf, sync::Arc, time::Duration};

use quinn_proto::{IdleTimeout, MtuDiscoveryConfig, TransportConfig, VarInt};

/// ALPN of every ROME VI connection. It names the stream and datagram layout, not the protocol
/// version (that stays in the first line of a stream).
pub const ALPN: &[u8] = b"romevi/1";

/// The name given to the TLS stack. SNI is not sent and the verifier ignores the name.
pub const SERVER_NAME: &str = "romevi.server";

/// Largest UDP payload this endpoint accepts or sends (an Ethernet frame less IPv4 and UDP
/// headers). Path MTU discovery probes up to quinn's default bound below it.
pub const MAX_UDP_PAYLOAD: u16 = 1472;

/// The first packet size: what every IPv6 path carries.
pub const INITIAL_MTU: u16 = 1200;

/// The transport's settings for one endpoint. [`Config::server`] and [`Config::game`] hold the
/// numbers of the protocol; tests change single fields.
#[derive(Clone, Debug)]
pub struct Config {
    /// Silence after which a connection ends, both sides. Also the handshake's limit.
    pub idle_timeout: Duration,
    /// How often an idle connection sends a PING so the peer's idle timer never fires.
    pub keep_alive: Option<Duration>,
    /// `connect` gives up after this long without a finished handshake.
    pub connect_timeout: Duration,
    /// Bidirectional streams the peer may have open at once. Unidirectional streams: none.
    pub max_streams: u32,
    /// Bytes the peer may send on one stream before this side reads them.
    pub stream_receive_window: u32,
    /// Bytes the peer may send on all streams together before this side reads them.
    pub receive_window: u32,
    /// Bytes this side keeps unacknowledged in flight on all streams together.
    pub send_window: u64,
    /// Received datagrams kept until read; the oldest are dropped past it.
    pub datagram_receive_buffer: usize,
    /// Datagrams waiting to be sent; the oldest are dropped past it, so stale state never queues.
    pub datagram_send_buffer: usize,
    /// The ALPN offered and accepted. Always [`ALPN`] outside this crate's tests.
    pub alpn: Vec<u8>,
    /// Where TLS secrets are appended (NSS key log format), if anywhere. The constructors read
    /// `ROMEVI_KEYLOGFILE`; see [`crate::keylog`].
    pub keylog: Option<PathBuf>,
    /// Limits that only a server applies.
    pub limits: Limits,
}

/// The most connections open at once from one IP address (an IPv6 /64 network) by default.
/// [`crate::Endpoint::limit_connections_per_ip`] sets another, up to
/// [`Limits::max_connections`].
pub const CONNECTIONS_PER_IP: usize = 32;

/// The handshakes one IP address (an IPv6 /64 network) may start within
/// [`Limits::handshake_window`] by default: two a second.
pub const HANDSHAKES_PER_IP: usize = 20;

/// What a server accepts.
#[derive(Clone, Debug)]
pub struct Limits {
    /// Connections open at once, handshakes included. Past it a new one is refused.
    pub max_connections: usize,
    /// Connections open at once from one IP address (an IPv6 address counts as its /64
    /// network).
    pub connections_per_ip: usize,
    /// Handshakes one IP address (an IPv6 /64 network) may start within
    /// [`Limits::handshake_window`].
    pub handshakes_per_ip: usize,
    /// The window of [`Limits::handshakes_per_ip`].
    pub handshake_window: Duration,
    /// Shared addresses: networks whose addresses each carry many peers (a proxy that forwards
    /// from its own addresses). An address in one of them is held to
    /// [`Limits::shared_connections`] and [`Limits::shared_handshakes`] instead of the limits
    /// per IP; it is still counted on its own (an IPv6 address as its /64 network).
    pub shared: Vec<crate::Network>,
    /// Connections open at once from one shared address.
    pub shared_connections: usize,
    /// Handshakes one shared address may start within [`Limits::handshake_window`].
    pub shared_handshakes: usize,
    /// Loopback sources skip the per-IP limits (the server's own tests and local tools).
    pub exempt_loopback: bool,
    /// Address validation by Retry for loopback sources too (other sources always get it).
    pub retry_loopback: bool,
    /// Who may reach the server directly, not through a relay's tunnel.
    pub direct: Direct,
}

/// Who may reach a server directly (not through a relay).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direct {
    /// Anyone.
    #[default]
    All,
    /// Only this machine and the home network (loopback, private, link-local, shared and
    /// unique-local addresses) and the link addresses the server registered
    /// ([`crate::Endpoint::direct_peer`]). Anything else is dropped before QUIC, unanswered.
    Local,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_connections: 320,
            connections_per_ip: CONNECTIONS_PER_IP,
            handshakes_per_ip: HANDSHAKES_PER_IP,
            handshake_window: Duration::from_secs(10),
            shared: Vec::new(),
            shared_connections: CONNECTIONS_PER_IP,
            shared_handshakes: HANDSHAKES_PER_IP,
            exempt_loopback: true,
            retry_loopback: false,
            direct: Direct::All,
        }
    }
}

impl Config {
    /// The server's side: 512 KiB per stream and 768 KiB per connection received, 4 MiB sent,
    /// 64 KiB of datagrams received and 32 KiB waiting to be sent: past it the oldest go, which on
    /// a line that is full are views a newer one has replaced.
    pub fn server() -> Self {
        Self {
            stream_receive_window: 512 * 1024,
            receive_window: 768 * 1024,
            send_window: 4 * 1024 * 1024,
            datagram_receive_buffer: 64 * 1024,
            datagram_send_buffer: 32 * 1024,
            ..Self::common()
        }
    }

    /// The game's side: 1 MiB per stream and 4 MiB per connection received, 256 KiB of received
    /// datagrams, 8 KiB of datagrams waiting to be sent.
    pub fn game() -> Self {
        Self {
            stream_receive_window: 1024 * 1024,
            receive_window: 4 * 1024 * 1024,
            send_window: 1024 * 1024,
            datagram_receive_buffer: 256 * 1024,
            datagram_send_buffer: 8 * 1024,
            ..Self::common()
        }
    }

    fn common() -> Self {
        Self {
            idle_timeout: Duration::from_secs(5),
            keep_alive: Some(Duration::from_secs(2)),
            connect_timeout: Duration::from_secs(3),
            max_streams: 8,
            stream_receive_window: 0,
            receive_window: 0,
            send_window: 0,
            datagram_receive_buffer: 0,
            datagram_send_buffer: 0,
            alpn: ALPN.to_vec(),
            keylog: crate::keylog::path(),
            limits: Limits::default(),
        }
    }

    pub(crate) fn transport(&self) -> Arc<TransportConfig> {
        let mut transport = TransportConfig::default();
        transport
            .max_concurrent_bidi_streams(VarInt::from_u32(self.max_streams))
            .max_concurrent_uni_streams(VarInt::from_u32(0))
            .max_idle_timeout(Some(
                IdleTimeout::try_from(self.idle_timeout).unwrap_or(IdleTimeout::from(VarInt::MAX)),
            ))
            .keep_alive_interval(self.keep_alive)
            .stream_receive_window(VarInt::from_u32(self.stream_receive_window))
            .receive_window(VarInt::from_u32(self.receive_window))
            .send_window(self.send_window)
            .datagram_receive_buffer_size(Some(self.datagram_receive_buffer))
            .datagram_send_buffer_size(self.datagram_send_buffer)
            .congestion_controller_factory(Arc::new(crate::congestion::FlooredCubic::default()))
            .initial_mtu(INITIAL_MTU)
            .mtu_discovery_config(Some(MtuDiscoveryConfig::default()));
        Arc::new(transport)
    }
}
