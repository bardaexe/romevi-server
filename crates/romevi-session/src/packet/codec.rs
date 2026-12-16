// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A packet's bytes: compact JSON, one a line.

use super::MAX_PACKET;
use crate::Error;
use serde::{Deserialize, Serialize};

/// The packets in the bytes of one `DATA` or `PUSH`: one a line.
pub fn lines(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
}

/// A packet's compact JSON. It never holds a newline byte (one in a string is escaped), so
/// packets can go one a line.
pub(super) fn encode<T: Serialize>(packet: &T) -> Result<Vec<u8>, Error> {
    let bytes = serde_json::to_vec(packet).map_err(|_| Error::BadFrame)?;
    if bytes.is_empty() || bytes.len() > MAX_PACKET {
        return Err(Error::BadFrame);
    }
    Ok(bytes)
}

pub(super) fn decode<T: for<'a> Deserialize<'a>>(bytes: &[u8]) -> Result<T, Error> {
    if bytes.is_empty() || bytes.len() > MAX_PACKET {
        return Err(Error::BadFrame);
    }
    serde_json::from_slice(bytes).map_err(|_| Error::BadFrame)
}
