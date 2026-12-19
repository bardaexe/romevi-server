// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Reading a server's roster without taking a seat, with its guest key (`INSPECT`). Whether the
//! request is allowed is the server's to check (`romevi-server`).
use crate::{Stream, error::transport};
use romevi_session::{
    CONNECT_TIMEOUT, Error, ROSTER_LIMIT, Snapshot, VERSION, Wire, key_word, parse_snapshot,
    validate_key,
};
use std::{net::SocketAddr, time::Instant};

/// The roster of the server at `address`, trusted as `trust` says, read with the guest `key`.
/// Nobody joins and the roster's revision does not change.
pub fn inspect(
    address: SocketAddr,
    trust: romevi_quic::Trust,
    key: &str,
) -> Result<Snapshot, Error> {
    validate_key(key)?;
    let quic = crate::connect(address, trust)?;
    let stream = quic
        .open_bi(Some(Instant::now() + CONNECT_TIMEOUT))
        .map_err(transport)?;
    let mut wire = Wire::over(Stream::from(stream))?;
    wire.write(&format!("INSPECT {VERSION} {}", key_word(key)))?;
    parse_snapshot(&wire.read_within(ROSTER_LIMIT)?)
}
