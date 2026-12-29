// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The link between a game server and its relay (version 1).
//!
//! The server dials the relay's link port from its game socket ([`dial`]); the relay answers
//! ([`accept`]). The relay proves the secret with its TLS key, which is derived from it and which
//! the server pins; the server proves it with `PROOF`, an HMAC over both sides' fresh nonces. Both
//! then derive the link's tunnel keys, and the relay sends `STATS` every [`STATS_EVERY`].

mod accept;
mod dial;
mod lines;
mod stats;

pub use accept::{Accepted, accept};
pub use dial::{DialError, Dialled, dial};
pub use lines::{Line, Lines, MAX_LINE, PROOF_BYTES, Refusal};
pub use stats::Stats;

use crate::secret::{NONCE_BYTES, Secret};
use hmac::{Hmac, Mac};
use romevi_quic::Config;
use sha2::Sha256;
use std::time::Duration;

/// The link's version, in `LINK` and `RELAY`: a relay and a server of other versions refuse each
/// other.
pub const VERSION: u32 = 1;
/// The ALPN of the link: a game's connection (`romevi/1`) never reaches the link, and the link
/// never reaches a game server's player side.
pub const ALPN: &[u8] = b"romevi-relay/1";
/// What the proof's HMAC covers first.
const PROOF_LABEL: &[u8] = b"romevi-relay-link-1";
/// Silence after which the relay drops a link.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(15);
/// How often an idle link sends a PING.
pub const KEEP_ALIVE: Duration = Duration::from_secs(5);
/// How often the relay sends `STATS`.
pub const STATS_EVERY: Duration = Duration::from_secs(5);
/// How long each side waits for the other's next handshake line.
pub const HANDSHAKE_TIME: Duration = Duration::from_secs(5);
/// Links open at once at the relay's link port (one is in use; the rest are a restarted
/// server's new link arriving before the old one timed out, or strangers).
pub const MAX_LINK_CONNECTIONS: usize = 64;
/// Links open at once from one address: the game server's old and new one, and two more that are
/// still closing. Strangers at one address never take every place.
pub const LINK_CONNECTIONS_PER_IP: usize = 4;
/// Bytes either side may have in flight on the control stream: a few lines.
const STREAM_WINDOW: u32 = 16 * 1024;

/// The close codes of a link.
pub mod close {
    /// The relay is stopping.
    pub const STOPPING: u32 = 1;
    /// A newer link from the server took this one's place.
    pub const REPLACED: u32 = 2;
    /// The handshake failed.
    pub const REFUSED: u32 = 3;
    /// The server is stopping, or its link ended.
    pub const UNLINKED: u32 = 4;
}

/// The relay's link endpoint's transport: one stream, no datagrams, a few connections.
pub fn relay_config() -> Config {
    let mut config = Config::server();
    config.idle_timeout = IDLE_TIMEOUT;
    config.keep_alive = Some(KEEP_ALIVE);
    config.max_streams = 1;
    config.stream_receive_window = STREAM_WINDOW;
    config.receive_window = STREAM_WINDOW;
    config.send_window = u64::from(STREAM_WINDOW);
    config.datagram_receive_buffer = 0;
    config.datagram_send_buffer = 0;
    config.alpn = ALPN.to_vec();
    config.limits.max_connections = MAX_LINK_CONNECTIONS;
    config.limits.connections_per_ip = LINK_CONNECTIONS_PER_IP;
    config
}

/// The server's proof: HMAC-SHA256 under the proof key of [`PROOF_LABEL`] and both nonces.
fn proof_mac(
    secret: &Secret,
    server_nonce: &[u8; NONCE_BYTES],
    relay_nonce: &[u8; NONCE_BYTES],
) -> Hmac<Sha256> {
    let key = secret.proof_key();
    let mut mac = Hmac::<Sha256>::new_from_slice(&key[..]).expect("HMAC takes any key");
    mac.update(PROOF_LABEL);
    mac.update(server_nonce);
    mac.update(relay_nonce);
    mac
}

/// The proof the server sends.
pub fn proof(
    secret: &Secret,
    server_nonce: &[u8; NONCE_BYTES],
    relay_nonce: &[u8; NONCE_BYTES],
) -> [u8; PROOF_BYTES] {
    proof_mac(secret, server_nonce, relay_nonce)
        .finalize()
        .into_bytes()
        .into()
}

/// Whether `proof` is right, compared in constant time.
pub fn proof_holds(
    secret: &Secret,
    server_nonce: &[u8; NONCE_BYTES],
    relay_nonce: &[u8; NONCE_BYTES],
    proof: &[u8; PROOF_BYTES],
) -> bool {
    proof_mac(secret, server_nonce, relay_nonce)
        .verify_slice(proof)
        .is_ok()
}

#[cfg(test)]
mod tests;
