// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! What the library gives a server back when it is polled: a signal about a player, words for
//! the anti-cheat on a player's PC, or how closely it wants to see a player. The record's schema
//! says which.

use crate::Signal;
use crate::codec::{Malformed, Reader, Writer};
use crate::signal;

const ASK: u16 = 2;
const WATCH: u16 = 3;

/// The longest words to a player's PC, in bytes (what a game connection carries).
pub const ASK_MAX: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Signal(Signal),
    /// Pass `body`, unread, to the PC of the player in seat `player`, while `connection` holds it.
    Ask {
        player: u64,
        connection: u32,
        /// At most [`ASK_MAX`] bytes.
        body: Vec<u8>,
    },
    /// Tell the library everything about the player in seat `player` (`full`), or only what it
    /// is told about everyone on a full server.
    Watch {
        player: u64,
        full: bool,
    },
}

impl Reply {
    /// The record's bytes; none when what it carries is longer than it may be.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let mut out = Writer::default();
        match self {
            Self::Signal(signal) => return signal.encode(),
            Self::Ask { body, .. } if body.len() > ASK_MAX => return None,
            Self::Ask {
                player,
                connection,
                body,
            } => out.u16(ASK).u64(*player).u32(*connection).bytes(body),
            Self::Watch { player, full } => out.u16(WATCH).u64(*player).u8((*full).into()),
        };
        Some(out.finish())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Malformed> {
        let mut read = Reader::new(bytes);
        match read.u16()? {
            signal::SCHEMA => Signal::decode(bytes).map(Self::Signal),
            ASK => Ok(Self::Ask {
                player: read.u64()?,
                connection: read.u32()?,
                body: read.rest(ASK_MAX)?,
            }),
            WATCH => {
                let watch = Self::Watch {
                    player: read.u64()?,
                    full: read.bool()?,
                };
                read.end()?;
                Ok(watch)
            }
            other => Err(Malformed::Schema(other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_comes_back_as_it_went() {
        for reply in [
            Reply::Signal(crate::signal::sample()),
            Reply::Ask {
                player: 3,
                connection: 4,
                body: vec![5; ASK_MAX],
            },
            Reply::Watch {
                player: 6,
                full: true,
            },
        ] {
            assert_eq!(Reply::decode(&reply.encode().unwrap()), Ok(reply));
        }
    }

    #[test]
    fn a_long_one_a_cut_one_and_another_schema_are_refused() {
        let long = Reply::Ask {
            player: 1,
            connection: 2,
            body: vec![0; ASK_MAX + 1],
        };
        assert_eq!(long.encode(), None);
        let watch = Reply::Watch {
            player: 1,
            full: false,
        };
        let bytes = watch.encode().unwrap();
        for cut in 0..bytes.len() {
            assert_eq!(Reply::decode(&bytes[..cut]), Err(Malformed::Form));
        }
        assert_eq!(Reply::decode(&[99, 0]), Err(Malformed::Schema(99)));
    }
}
