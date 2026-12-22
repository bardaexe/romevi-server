// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What to put on the player's character and what to give back, from the ranks the server keeps
//! and what the game reads: pure, with the game behind [`Character`].
//!
//! Before the first rank put on an attribute in a session, the rank the game had is noted; an
//! attribute the server no longer keeps, and every one at the session's end, gets that rank back
//! (the game's default when the game gave none), so the character leaves the server as it came.
//! The note outlives a new character (a spawn, a skin): whether the game keeps a rank with the
//! player or with each ped is not yet checked in the game, and either way the first rank is the
//! character's own.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// How long the ranks are put on until the game reads them back: a character the game is still
/// making may not take them at once.
pub(super) const TRY_FOR: Duration = Duration::from_secs(10);

/// The game, as the attribute ranks need it.
pub(super) trait Character {
    /// The player's own character now; none while there is none.
    fn ped(&mut self) -> Option<u128>;
    /// The rank of `attribute` on `ped` as the game reads it; none when it gives none.
    fn rank(&mut self, ped: u128, attribute: u8) -> Option<i64>;
    /// Set the base rank of `attribute` on `ped`.
    fn set(&mut self, ped: u128, attribute: u8, rank: u8);
    /// Put `attribute` on `ped` back to the game's default rank.
    fn reset(&mut self, ped: u128, attribute: u8);
}

/// How a frame ended, for the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    /// Nothing to do, or still trying.
    Nothing,
    /// The game reads every rank back.
    Settled,
    /// [`TRY_FOR`] went by without the game reading every rank back.
    GaveUp,
}

/// The ranks the server keeps, and what this game did with them.
#[derive(Debug, Default)]
pub(crate) struct Ranks {
    /// By attribute, as the server last said.
    wanted: BTreeMap<u8, u8>,
    /// The character the ranks were last put on.
    ped: Option<u128>,
    /// Attributes this game put a rank on in this session, with the rank the game had before
    /// (none when it gave none): given back when they go.
    before: BTreeMap<u8, Option<u8>>,
    /// Attributes to give back, with the rank to give back.
    give_back: BTreeMap<u8, Option<u8>>,
    /// Until when the ranks are put on; none once the game read them back or time ran out.
    until: Option<Instant>,
}

impl Ranks {
    /// The server said these are the ranks (every one it keeps), at `now`.
    pub(super) fn told(&mut self, ranks: Vec<(u8, u8)>, now: Instant) {
        self.wanted = ranks.into_iter().collect();
        let dropped: Vec<u8> = self
            .before
            .keys()
            .filter(|attribute| !self.wanted.contains_key(attribute))
            .copied()
            .collect();
        for attribute in dropped {
            if let Some(rank) = self.before.remove(&attribute) {
                self.give_back.insert(attribute, rank);
            }
        }
        self.until = (!self.wanted.is_empty()).then_some(now + TRY_FOR);
    }

    /// The session ended: what this game put on is given back, and the server's ranks are void.
    pub(super) fn ended(&mut self) {
        self.wanted.clear();
        self.give_back.append(&mut self.before);
        self.until = None;
    }

    /// Whether a rank is kept, or waits to be given back.
    pub(super) fn holds(&self) -> bool {
        !self.wanted.is_empty() || !self.before.is_empty() || !self.give_back.is_empty()
    }

    /// Once a frame: give back what is to go, and put the wanted ranks on until the game reads
    /// them back. A new character (a spawn, a skin) is tried again for [`TRY_FOR`].
    pub(super) fn frame(&mut self, character: &mut impl Character, now: Instant) -> Outcome {
        // Nothing kept and nothing to give back: the game is not asked anything.
        if self.wanted.is_empty() && self.give_back.is_empty() {
            return Outcome::Nothing;
        }
        let Some(ped) = character.ped() else {
            return Outcome::Nothing;
        };
        if self.ped != Some(ped) {
            self.ped = Some(ped);
            self.until = (!self.wanted.is_empty()).then_some(now + TRY_FOR);
        }
        for (attribute, rank) in std::mem::take(&mut self.give_back) {
            match rank {
                Some(rank) => character.set(ped, attribute, rank),
                None => character.reset(ped, attribute),
            }
        }
        let Some(until) = self.until else {
            return Outcome::Nothing;
        };
        if now > until {
            self.until = None;
            return Outcome::GaveUp;
        }
        if self.put_on(character, ped) {
            self.until = None;
            return Outcome::Settled;
        }
        Outcome::Nothing
    }

    /// Set each wanted rank the game does not read; whether it read every one already.
    fn put_on(&mut self, character: &mut impl Character, ped: u128) -> bool {
        let mut read_back = true;
        for (&attribute, &rank) in &self.wanted {
            let read = character.rank(ped, attribute);
            self.before
                .entry(attribute)
                .or_insert_with(|| read.and_then(|read| u8::try_from(read).ok()));
            if read != Some(i64::from(rank)) {
                character.set(ped, attribute, rank);
                read_back = false;
            }
        }
        read_back
    }
}
