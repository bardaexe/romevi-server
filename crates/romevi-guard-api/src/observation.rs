// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! What a server tells the anti-cheat library happened: when, to which seat, and a body whose
//! layout belongs to its kind. The kinds are added here with the server code that sends them;
//! this version names none.

use crate::RECORD_MAX;
use crate::codec::{Malformed, Reader, Writer};

/// The record's schema.
const SCHEMA: u16 = 1;
/// Bytes before the body: the schema, the kind, the time and the seat.
const HEAD: usize = 2 + 2 + 8 + 8;
/// The longest body, in bytes.
pub const BODY_MAX: usize = RECORD_MAX - HEAD;

/// Something the server saw or did. It states a fact and judges nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation {
    /// What the body holds ([`crate::facts::Fact`]).
    pub kind: u16,
    /// The server's clock, in milliseconds.
    pub at: u64,
    /// The player's seat id; 0 when it is about no one player.
    pub player: u64,
    /// At most [`BODY_MAX`] bytes.
    pub body: Vec<u8>,
}

impl Observation {
    /// The record's bytes; none when the body is longer than [`BODY_MAX`].
    pub fn encode(&self) -> Option<Vec<u8>> {
        if self.body.len() > BODY_MAX {
            return None;
        }
        let mut out = Writer::default();
        out.u16(SCHEMA)
            .u16(self.kind)
            .u64(self.at)
            .u64(self.player)
            .bytes(&self.body);
        Some(out.finish())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Malformed> {
        let mut read = Reader::new(bytes);
        read.schema(SCHEMA)?;
        Ok(Self {
            kind: read.u16()?,
            at: read.u64()?,
            player: read.u64()?,
            body: read.rest(BODY_MAX)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_observation_comes_back_as_it_went() {
        for body in [Vec::new(), vec![7; 3], vec![1; BODY_MAX]] {
            let sent = Observation {
                kind: 9,
                at: u64::MAX,
                player: 12,
                body,
            };
            let bytes = sent.encode().unwrap();
            assert!(bytes.len() <= RECORD_MAX);
            assert_eq!(Observation::decode(&bytes), Ok(sent));
        }
    }

    #[test]
    fn a_long_body_a_short_record_and_another_schema_are_refused() {
        let mut observation = Observation {
            kind: 1,
            at: 2,
            player: 3,
            body: vec![0; BODY_MAX + 1],
        };
        assert_eq!(observation.encode(), None);
        observation.body.clear();
        let mut bytes = observation.encode().unwrap();
        for cut in 0..bytes.len() {
            assert_eq!(Observation::decode(&bytes[..cut]), Err(Malformed::Form));
        }
        let mut long = bytes.clone();
        long.extend(vec![0; BODY_MAX + 1]);
        assert_eq!(Observation::decode(&long), Err(Malformed::Form));
        bytes[0] = 2;
        assert_eq!(Observation::decode(&bytes), Err(Malformed::Schema(2)));
    }
}
