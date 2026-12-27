// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A new QUIC connection to a server, and its control stream.

use crate::{
    Stream,
    error::{closed, transport},
    punch::Punch,
    tries::{Missed, Socket, two_tries},
};
use romevi_quic::{Config, Endpoint, Trust};
use romevi_session::{CONNECT_TIMEOUT, Error, Wire};
use std::{net::SocketAddr, sync::atomic::AtomicBool, time::Instant};

/// Set once a connection of this game worked only on the plain UDP socket, after the tuned one
/// heard nothing: later connections start there.
static PLAIN_NEEDED: AtomicBool = AtomicBool::new(false);

/// A new QUIC connection to `address` (its own endpoint, a socket of the server's address
/// family), trusted as `trust` says. Tried on the tuned UDP socket; when that heard nothing in
/// the connect timeout, once more on a plain one (the module `tries` says when).
pub fn connect(address: SocketAddr, trust: Trust) -> Result<romevi_quic::Connection, Error> {
    let tried = two_tries(address, &PLAIN_NEEDED, |socket| {
        attempt(address, trust, socket)
    });
    match tried {
        Ok((connection, route)) => {
            tracing::info!("{}", route.said());
            Ok(connection)
        }
        Err(Missed::Open(error)) => Err(transport(error).into()),
        Err(Missed::Connect { reason, .. }) => Err(closed(reason)),
    }
}

/// One try on its own endpoint, on `socket`.
fn attempt(
    address: SocketAddr,
    trust: Trust,
    socket: Socket,
) -> Result<romevi_quic::Connection, Missed> {
    let open = match socket {
        Socket::Tuned => Endpoint::client_for,
        Socket::Plain => Endpoint::client_plain_for,
    };
    let endpoint = open(address, Config::game()).map_err(Missed::Open)?;
    endpoint
        .connect(address, trust)
        .map_err(|reason| Missed::Connect {
            reason,
            heard: endpoint.heard(),
        })
}

/// A connection and its control stream; through the server's router when a `punch` is given.
pub(crate) fn control(
    address: SocketAddr,
    trust: Trust,
    punch: Option<&Punch>,
) -> Result<(romevi_quic::Connection, Wire<Stream>), Error> {
    let quic = match punch {
        Some(punch) => punch.connect(address, trust)?,
        None => connect(address, trust)?,
    };
    let stream = quic
        .open_bi(Some(Instant::now() + CONNECT_TIMEOUT))
        .map_err(transport)?;
    let wire = Wire::over(Stream::from(stream))?;
    Ok((quic, wire))
}
