// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! The questions a game knows on the [`pipe`](crate::pipe), by their topic, and what they and
//! their answers hold. A game that does not know one answers it with no body, so a new topic
//! needs no new interface version.
//!
//! The pipe has one question at a time, so what the server's side has to say to the anti-cheat
//! waits in the game until it is asked for ([`PASS`]).

use crate::codec::{Malformed, Reader, Writer};

/// Words between the anti-cheat's two sides, which the game carries without reading. The
/// question brings words for the server, the answer brings words from it; both are a [`Pass`].
pub const PASS: u32 = 1;
/// Which seat the game has now. No question body; the answer is a [`Seat`].
pub const SEAT: u32 = 2;

/// The longest words in a [`Pass`], in bytes: what one packet to or from the server holds.
pub const WORDS_MAX: usize = 1024;

/// Words for or from the server's side.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pass {
    /// The session they belong to ([`Seat::session`]). The game drops words of another one: a
    /// player can change servers without closing the game.
    pub session: u64,
    /// None: nothing to say.
    pub words: Option<Vec<u8>>,
}

impl Pass {
    /// None when the words are longer than [`WORDS_MAX`].
    pub fn encode(&self) -> Option<Vec<u8>> {
        let mut out = Writer::default();
        out.u64(self.session).u8(self.words.is_some().into());
        let words = self.words.as_deref().unwrap_or_default();
        out.bytes(words);
        (words.len() <= WORDS_MAX).then(|| out.finish())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Malformed> {
        let mut read = Reader::new(bytes);
        let session = read.u64()?;
        let words = match read.bool()? {
            true => Some(read.rest(WORDS_MAX)?),
            false => None,
        };
        read.end()?;
        Ok(Self { session, words })
    }
}

/// Where the game plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seat {
    /// The game's session: one more each time it goes to another server. 0 before the first.
    pub session: u64,
    /// The player's number on the server while the game is on it.
    pub player: Option<u64>,
}

impl Seat {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Writer::default();
        out.u64(self.session).u8(self.player.is_some().into());
        out.u64(self.player.unwrap_or_default());
        out.finish()
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Malformed> {
        let mut read = Reader::new(bytes);
        let session = read.u64()?;
        let seated = read.bool()?;
        let player = read.u64()?;
        read.end()?;
        Ok(Self {
            session,
            player: seated.then_some(player),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_come_back_as_they_went_up_to_the_longest() {
        for words in [None, Some(Vec::new()), Some(vec![7; WORDS_MAX])] {
            let pass = Pass { session: 3, words };
            assert_eq!(Pass::decode(&pass.encode().unwrap()), Ok(pass));
        }
        let long = Pass {
            session: 3,
            words: Some(vec![7; WORDS_MAX + 1]),
        };
        assert_eq!(long.encode(), None);
        let mut bytes = vec![3, 0, 0, 0, 0, 0, 0, 0, 1];
        bytes.extend([7; WORDS_MAX + 1]);
        for wrong in [&bytes[..], &bytes[..8], &[0; 10], &[2; 9]] {
            assert_eq!(Pass::decode(wrong), Err(Malformed::Form));
        }
    }

    /// The bytes themselves: the anti-cheat is built apart from this crate.
    #[test]
    fn a_seat_has_a_fixed_form() {
        let seat = Seat {
            session: 2,
            player: Some(9),
        };
        assert_eq!(
            seat.encode(),
            [2, 0, 0, 0, 0, 0, 0, 0, 1, 9, 0, 0, 0, 0, 0, 0, 0]
        );
        for seat in [seat, Seat::default()] {
            assert_eq!(Seat::decode(&seat.encode()), Ok(seat));
        }
        assert_eq!(Seat::decode(&[1; 9]), Err(Malformed::Form));
    }
}
