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

/// The most characters of a packet's kind that [`kind`] gives.
const KIND_CHARS: usize = 32;

/// The kind a packet says it is (`fight.shot`), for a log line about one that could not be read:
/// `unknown` when it says none, and never more than the characters kinds are made of.
pub fn kind(line: &[u8]) -> String {
    #[derive(Deserialize)]
    struct Tagged {
        t: String,
    }
    let said = serde_json::from_slice::<Tagged>(line).map_or(String::new(), |tagged| tagged.t);
    let kind: String = said
        .chars()
        .filter(|c| c.is_ascii_lowercase() || matches!(c, '.' | '_'))
        .take(KIND_CHARS)
        .collect();
    if kind.is_empty() {
        "unknown".to_owned()
    } else {
        kind
    }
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
