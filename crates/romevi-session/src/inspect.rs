// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One-shot lobby discovery uses the guest credential without occupying a seat.
//! The server checks the request in `romevi-server`.

use std::{net::SocketAddr, time::Instant};

use crate::{CONNECT_TIMEOUT, Error, Snapshot, VERSION, Wire, parse_snapshot, validate_key};

/// Read the lobby roster without joining or changing its revision: `INSPECT` on one stream of a
/// new connection to `address`, trusted as `trust` says.
///
/// # Errors
/// Returns an error when the server is unreachable or not the one trusted, the guest key is
/// rejected, or the peer uses an incompatible protocol.
pub fn inspect(
    address: SocketAddr,
    trust: romevi_quic::Trust,
    key: &str,
) -> Result<Snapshot, Error> {
    validate_key(key)?;
    let connection = crate::connect(address, trust)?;
    let mut wire = Wire::over(connection.open_bi(Some(Instant::now() + CONNECT_TIMEOUT))?)?;
    let key = if key.is_empty() { "-" } else { key };
    wire.write(&format!("INSPECT {VERSION} {key}"))?;
    parse_snapshot(&wire.read()?)
}
