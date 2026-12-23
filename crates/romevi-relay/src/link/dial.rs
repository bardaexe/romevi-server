// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game server's side of the link: dial the relay from the game socket, prove the secret,
//! and take the link's tunnel keys.

use super::{ALPN, HANDSHAKE_TIME, Line, Lines, Refusal, VERSION, close, proof};
use crate::secret::{Secret, nonce};
use romevi_quic::{Connection, Endpoint, Reason, Trust, tunnel::Keys};
use std::{fmt, io, net::SocketAddr, time::Instant};

/// A link the relay took.
pub struct Dialled {
    /// The link's connection.
    pub connection: Connection,
    /// The control stream, where `STATS` arrives.
    pub lines: Lines,
    /// The tunnel keys of this link.
    pub keys: Keys,
    /// The relay's players' port.
    pub players_port: u16,
    /// The players' address relay.toml names (`public`), if any, as written there.
    pub public: Option<String>,
}

/// Why a link did not come up.
#[derive(Debug)]
pub enum DialError {
    /// The relay's key is not the one the secret makes: another secret (or not this relay).
    Identity,
    /// The relay refused the proof or the version.
    Refused(Refusal),
    /// The relay speaks another link version.
    Version(u32),
    /// No connection: the relay did not answer, or refused it.
    Connect(Reason),
    /// The control stream failed.
    Stream(io::Error),
}

impl fmt::Display for DialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DialError::Identity | DialError::Refused(Refusal::Secret) => f.write_str(
                "did not prove the secret: relay_secret in the server's secrets.toml and secret in the relay's relay.toml must be the same",
            ),
            DialError::Refused(Refusal::Version) => write!(
                f,
                "speaks another link version than this server's ({VERSION}): update the relay and the server together"
            ),
            DialError::Version(version) => write!(
                f,
                "speaks link version {version}, this server {VERSION}: update the relay and the server together"
            ),
            DialError::Connect(reason) => write!(f, "did not answer ({reason:?})"),
            DialError::Stream(error) => write!(f, "broke off the link ({error})"),
        }
    }
}

impl From<io::Error> for DialError {
    fn from(error: io::Error) -> Self {
        DialError::Stream(error)
    }
}

/// Dials the relay's link port at `relay` from `endpoint` (the game socket), pinning the key the
/// secret makes, and runs the handshake by `deadline`. `relay` is registered as a direct peer
/// first, so a server that lets in only its home network still hears it.
pub fn dial(endpoint: &Endpoint, relay: SocketAddr, secret: &Secret) -> Result<Dialled, DialError> {
    endpoint.direct_peer(relay);
    let connection = endpoint
        .connect_as(relay, Trust::Key(secret.fingerprint()), ALPN)
        .map_err(|reason| match reason {
            Reason::Identity => DialError::Identity,
            other => DialError::Connect(other),
        })?;
    let handshake = || -> Result<Dialled, DialError> {
        let deadline = Some(Instant::now() + HANDSHAKE_TIME);
        let mut lines = Lines::new(connection.open_bi(deadline)?);
        let server_nonce = nonce();
        lines.send(
            &Line::Link {
                version: VERSION,
                nonce: server_nonce,
            },
            deadline,
        )?;
        let (relay_nonce, players_port, public) = match lines.next(deadline)? {
            Line::Relay { version, .. } if version != VERSION => {
                return Err(DialError::Version(version));
            }
            Line::Relay {
                nonce,
                players_port,
                public,
                ..
            } => (nonce, players_port, public),
            Line::Refused(why) => return Err(DialError::Refused(why)),
            _ => return Err(unexpected().into()),
        };
        lines.send(
            &Line::Proof(proof(secret, &server_nonce, &relay_nonce)),
            deadline,
        )?;
        match lines.next(deadline)? {
            Line::Linked => {}
            Line::Refused(why) => return Err(DialError::Refused(why)),
            _ => return Err(unexpected().into()),
        }
        Ok(Dialled {
            connection: connection.clone(),
            lines,
            keys: secret.tunnel_keys(&server_nonce, &relay_nonce),
            players_port,
            public,
        })
    };
    handshake().inspect_err(|_| connection.close(close::REFUSED, "link refused"))
}

fn unexpected() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "a line out of turn")
}
