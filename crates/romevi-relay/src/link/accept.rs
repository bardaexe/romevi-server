// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The relay's side of the link: answer a server's `LINK`, check its proof, and take the
//! link's tunnel keys.

use super::{HANDSHAKE_TIME, Line, Lines, Refusal, VERSION, proof_holds};
use crate::secret::{Secret, nonce};
use romevi_quic::{Connection, tunnel::Keys};
use std::{io, net::SocketAddr, time::Instant};

/// A link whose server proved the secret.
pub struct Accepted {
    /// The server's address as the relay sees it (its router's, outside).
    pub server: SocketAddr,
    /// The control stream, where `STATS` goes.
    pub lines: Lines,
    /// The tunnel keys of this link.
    pub keys: Keys,
}

/// Runs the handshake on a new link connection: `Ok(Err(why))` when the server was refused
/// (and told), `Err` when the stream failed.
pub fn accept(
    connection: &Connection,
    secret: &Secret,
    players_port: u16,
    public: Option<&str>,
) -> io::Result<Result<Accepted, Refusal>> {
    let deadline = Some(Instant::now() + HANDSHAKE_TIME);
    let server = connection
        .remote_address()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "the link closed"))?;
    let mut lines = Lines::new(connection.accept_bi(deadline)?);
    let server_nonce = match lines.next(deadline)? {
        line @ Line::Link { .. } if !line.same_version() => {
            return refuse(&lines, Refusal::Version, deadline);
        }
        Line::Link { nonce, .. } => nonce,
        _ => return Err(out_of_turn()),
    };
    let relay_nonce = nonce();
    lines.send(
        &Line::Relay {
            version: VERSION,
            nonce: relay_nonce,
            players_port,
            public: public.map(str::to_owned),
        },
        deadline,
    )?;
    let Line::Proof(proof) = lines.next(deadline)? else {
        return Err(out_of_turn());
    };
    if !proof_holds(secret, &server_nonce, &relay_nonce, &proof) {
        return refuse(&lines, Refusal::Secret, deadline);
    }
    lines.send(&Line::Linked, deadline)?;
    Ok(Ok(Accepted {
        server,
        lines,
        keys: secret.tunnel_keys(&server_nonce, &relay_nonce),
    }))
}

/// Tells the server why, and waits (by `deadline`) until it had the line.
fn refuse(
    lines: &Lines,
    why: Refusal,
    deadline: Option<Instant>,
) -> io::Result<Result<Accepted, Refusal>> {
    lines.send(&Line::Refused(why), deadline)?;
    lines.stream().finish()?;
    let _ = lines.stream().wait_finished(deadline);
    Ok(Err(why))
}

fn out_of_turn() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "a line out of turn")
}
