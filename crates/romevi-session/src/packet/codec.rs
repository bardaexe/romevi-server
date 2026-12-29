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

/// The most bytes a number takes as JSON (`-1.7976931348623157e308`), and what goes around a
/// value: quotes, a comma, a colon.
const NUMBER_BYTES: usize = 24;
const AROUND_BYTES: usize = 4;
/// The most bytes one byte of a string takes as JSON: `\u001f`.
const ESCAPED_BYTES: usize = 6;

/// Whether `value` is sure to take at most `bytes` as JSON: found without writing it, and at
/// once for a large one. A value that fits only just is not said to.
pub fn surely_within(value: &serde_json::Value, bytes: usize) -> bool {
    left_after(value, bytes).is_some()
}

/// What is left of `room` after `value` at its longest.
fn left_after(value: &serde_json::Value, room: usize) -> Option<usize> {
    use serde_json::Value;
    let text = |text: &str, room: usize| {
        room.checked_sub(AROUND_BYTES + text.len().checked_mul(ESCAPED_BYTES)?)
    };
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => {
            room.checked_sub(AROUND_BYTES + NUMBER_BYTES)
        }
        Value::String(value) => text(value, room),
        Value::Array(values) => values
            .iter()
            .try_fold(room.checked_sub(AROUND_BYTES)?, |room, value| {
                left_after(value, room)
            }),
        Value::Object(fields) => fields
            .iter()
            .try_fold(room.checked_sub(AROUND_BYTES)?, |room, (name, value)| {
                left_after(value, text(name, room)?)
            }),
    }
}

pub(super) fn decode<T: for<'a> Deserialize<'a>>(bytes: &[u8]) -> Result<T, Error> {
    if bytes.is_empty() || bytes.len() > MAX_PACKET {
        return Err(Error::BadFrame);
    }
    serde_json::from_slice(bytes).map_err(|_| Error::BadFrame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_is_sure_to_fit_fits() {
        for value in [
            json!(null),
            json!(-f64::MIN_POSITIVE),
            json!(u64::MAX),
            json!("\u{1}\"\\\u{1f}"),
            json!([1, [], {}, [[-1.5]]]),
            json!({"a\n": {"b": ["", true]}, "": null}),
        ] {
            let written = serde_json::to_vec(&value).unwrap().len();
            let least = (0..).find(|bytes| surely_within(&value, *bytes)).unwrap();
            assert!(least >= written, "{value}: {least} for {written} bytes");
            // Nor is more asked for than a small message has room for.
            assert!(
                least <= written * 16,
                "{value}: {least} for {written} bytes"
            );
        }
    }

    #[test]
    fn a_large_value_is_not_said_to_fit() {
        assert!(!surely_within(&json!("x".repeat(100)), 100));
        assert!(!surely_within(&json!(vec![0; 100]), 150));
    }
}
