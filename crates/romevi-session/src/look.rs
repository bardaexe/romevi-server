// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A look: who a player is drawn as. A model (a ped model's 64-bit key) and the pieces of that
//! model's own wardrobe (32-bit hashes) put on it, in their order, with the colour key of each
//! piece not worn in its normal colour (`variants`). The server keeps a player's
//! look and orders their game to become it ([`crate::Order::Look`]); every other game draws the
//! player's stand-in in it ([`crate::Order::Looks`]).
//!
//! The protocol checks the shape only ([`Look::check`]): which pieces a model takes is the
//! game's to say, and the game answers with the pieces it refused
//! ([`crate::packet::ToServer::LookMade`]).

use crate::limits::MAX_LOOK_PIECES;
use serde::{Deserialize, Serialize};

/// A model and the pieces put on it: `variants` are `(piece, colour key)`, sorted by piece, for
/// the pieces worn in another colour than their normal one (none: every piece in its normal
/// colour; a look kept before colours were carried reads without them).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Look {
    pub model: u64,
    pub pieces: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<(u32, u32)>,
}

/// Why a look is no look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LookProblem {
    #[error("a look needs a model")]
    NoModel,
    #[error("a look has at most {MAX_LOOK_PIECES} pieces; this one has {0}")]
    TooManyPieces(usize),
    #[error("a piece of a look is never 0")]
    ZeroPiece,
    #[error("piece {0:08X} is in the look twice")]
    PieceTwice(u32),
    #[error("piece {0:08X} has a colour but is not in the look")]
    ColourNotListed(u32),
    #[error("piece {0:08X} has two colours")]
    ColourTwice(u32),
    #[error("the colour of piece {0:08X} is 0")]
    ZeroColour(u32),
}

impl Look {
    /// A look with every piece in its normal colour.
    pub fn new(model: u64, pieces: Vec<u32>) -> Self {
        Self::with_variants(model, pieces, Vec::new())
    }

    /// A look with the colour keys `variants` (`(piece, key)`, put in order by piece here).
    pub fn with_variants(model: u64, pieces: Vec<u32>, mut variants: Vec<(u32, u32)>) -> Self {
        variants.sort_unstable();
        Self {
            model,
            pieces,
            variants,
        }
    }

    /// Whether this is a look: a model, at most [`MAX_LOOK_PIECES`] pieces, none 0, none twice,
    /// and its colours [`check_variants`].
    pub fn check(&self) -> Result<(), LookProblem> {
        check(self.model, &self.pieces)?;
        check_variants(&self.pieces, &self.variants)
    }
}

/// [`Look::check`] for a model and pieces that are not a [`Look`] yet (an order's fields).
pub fn check(model: u64, pieces: &[u32]) -> Result<(), LookProblem> {
    if model == 0 {
        return Err(LookProblem::NoModel);
    }
    if pieces.len() > MAX_LOOK_PIECES {
        return Err(LookProblem::TooManyPieces(pieces.len()));
    }
    for (index, piece) in pieces.iter().enumerate() {
        if *piece == 0 {
            return Err(LookProblem::ZeroPiece);
        }
        if pieces[..index].contains(piece) {
            return Err(LookProblem::PieceTwice(*piece));
        }
    }
    Ok(())
}

/// Whether `variants` are the colours of `pieces`: each of a listed piece, none twice, no key 0.
pub fn check_variants(pieces: &[u32], variants: &[(u32, u32)]) -> Result<(), LookProblem> {
    for (index, &(piece, key)) in variants.iter().enumerate() {
        if !pieces.contains(&piece) {
            return Err(LookProblem::ColourNotListed(piece));
        }
        if variants[..index].iter().any(|&(other, _)| other == piece) {
            return Err(LookProblem::ColourTwice(piece));
        }
        if key == 0 {
            return Err(LookProblem::ZeroColour(piece));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model's key, as the game names models.
    const MODEL: u64 = 0xF696_E2E6_6386_F821;

    #[test]
    fn a_look_is_a_model_and_at_most_its_pieces_each_once() {
        assert_eq!(Look::new(MODEL, vec![]).check(), Ok(()));
        assert_eq!(Look::new(MODEL, vec![1, 2, 3]).check(), Ok(()));
        let full: Vec<u32> = (1..=MAX_LOOK_PIECES as u32).collect();
        assert_eq!(Look::new(MODEL, full.clone()).check(), Ok(()));
        let mut over = full;
        over.push(u32::MAX);
        assert_eq!(
            Look::new(MODEL, over).check(),
            Err(LookProblem::TooManyPieces(MAX_LOOK_PIECES + 1))
        );
        assert_eq!(Look::new(0, vec![1]).check(), Err(LookProblem::NoModel));
        assert_eq!(
            Look::new(MODEL, vec![1, 0]).check(),
            Err(LookProblem::ZeroPiece)
        );
        assert_eq!(
            Look::new(MODEL, vec![7, 8, 7]).check(),
            Err(LookProblem::PieceTwice(7))
        );
    }

    #[test]
    fn colours_are_of_listed_pieces_each_once_and_never_0() {
        let look = Look::with_variants(MODEL, vec![1, 2, 3], vec![(3, 0x55), (1, 0x66)]);
        assert_eq!(look.variants, vec![(1, 0x66), (3, 0x55)]);
        assert_eq!(look.check(), Ok(()));
        assert_eq!(
            Look::with_variants(MODEL, vec![1], vec![(2, 0x55)]).check(),
            Err(LookProblem::ColourNotListed(2))
        );
        assert_eq!(
            Look::with_variants(MODEL, vec![1], vec![(1, 0x55), (1, 0x66)]).check(),
            Err(LookProblem::ColourTwice(1))
        );
        assert_eq!(
            Look::with_variants(MODEL, vec![1], vec![(1, 0)]).check(),
            Err(LookProblem::ZeroColour(1))
        );
    }

    #[test]
    fn a_look_without_colours_reads_and_writes_as_before() {
        let look = Look::with_variants(MODEL, vec![1, 2], vec![(2, 0x55)]);
        let text = serde_json::to_string(&look).unwrap();
        assert_eq!(
            text,
            format!(r#"{{"model":{MODEL},"pieces":[1,2],"variants":[[2,85]]}}"#)
        );
        assert_eq!(serde_json::from_str::<Look>(&text).unwrap(), look);
        let plain = format!(r#"{{"model":{MODEL},"pieces":[1,2]}}"#);
        assert_eq!(
            serde_json::from_str::<Look>(&plain).unwrap(),
            Look::new(MODEL, vec![1, 2])
        );
    }

    #[test]
    fn a_model_key_past_the_signed_range_travels_whole() {
        let look = Look::new(MODEL, vec![0xE90B_86E6]);
        let text = serde_json::to_string(&look).unwrap();
        assert_eq!(
            text,
            format!(r#"{{"model":{MODEL},"pieces":[{}]}}"#, 0xE90B_86E6u32)
        );
        assert_eq!(serde_json::from_str::<Look>(&text).unwrap(), look);
    }
}
