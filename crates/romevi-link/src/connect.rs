// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A new QUIC connection to a server, and its control stream.

use crate::{
    Stream,
    error::{closed, transport},
    punch::Punch,
};
use romevi_quic::Trust;
use romevi_session::{CONNECT_TIMEOUT, Error, Wire};
use std::{net::SocketAddr, time::Instant};

/// A new QUIC connection to `address` (its own endpoint, a socket of the server's address
/// family), trusted as `trust` says.
pub fn connect(address: SocketAddr, trust: Trust) -> Result<romevi_quic::Connection, Error> {
    let endpoint = romevi_quic::Endpoint::client_for(address, romevi_quic::Config::game())
        .map_err(transport)?;
    endpoint.connect(address, trust).map_err(closed)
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
