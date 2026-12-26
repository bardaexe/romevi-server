// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How much each model's tank takes, in litres. The server has no game files, so the games that
//! simulate a vehicle say it, and it counts once the games of two accounts say the same. Until then
//! every tank is a usual one: a single game can make no tank small, or large.
use std::collections::BTreeMap;

use romevi_session::fuel::MAX_TANK_LITRES;

/// What most of the game's cars hold (seen on its streets: motorcycles 15, cars 50, trucks 250
/// and 500).
pub(crate) const USUAL_LITRES: u16 = 50;
/// How many accounts' games must say the same.
const AGREED: usize = 2;
/// The most accounts whose word is kept for one model that is not settled, and the most models.
const MOST_WORDS: usize = 16;
const MOST_MODELS: usize = 4096;

/// What is known of one model's tank.
#[derive(Debug, PartialEq, Eq)]
enum Size {
    /// What each account's game said.
    Said(BTreeMap<String, u16>),
    /// Two said the same: it stays.
    Known(u16),
}

/// The tanks' sizes, by model.
#[derive(Debug, Default)]
pub(crate) struct Tanks(BTreeMap<u64, Size>);

impl Tanks {
    /// `account`'s game says that `model`'s tank takes `litres`.
    pub(crate) fn said(&mut self, model: u64, account: &str, litres: u16) {
        if !(1..=MAX_TANK_LITRES).contains(&litres)
            || (self.0.len() >= MOST_MODELS && !self.0.contains_key(&model))
        {
            return;
        }
        let size = self
            .0
            .entry(model)
            .or_insert_with(|| Size::Said(BTreeMap::new()));
        let Size::Said(words) = size else {
            return;
        };
        if words.len() < MOST_WORDS || words.contains_key(account) {
            words.insert(account.to_owned(), litres);
        }
        if words.values().filter(|said| **said == litres).count() >= AGREED {
            *size = Size::Known(litres);
        }
    }

    /// What `model`'s tank takes, in litres.
    pub(crate) fn litres(&self, model: u64) -> u16 {
        match self.0.get(&model) {
            Some(Size::Known(litres)) => *litres,
            _ => USUAL_LITRES,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRUCK: u64 = 7;

    #[test]
    fn a_tank_is_a_usual_one_until_two_accounts_say_the_same() {
        let mut tanks = Tanks::default();
        assert_eq!(tanks.litres(TRUCK), USUAL_LITRES);
        for _ in 0..3 {
            tanks.said(TRUCK, "liar", 1);
        }
        assert_eq!(tanks.litres(TRUCK), USUAL_LITRES, "one account alone");
        tanks.said(TRUCK, "one", 500);
        assert_eq!(tanks.litres(TRUCK), USUAL_LITRES, "they differ");
        tanks.said(TRUCK, "two", 500);
        assert_eq!(tanks.litres(TRUCK), 500);
        tanks.said(TRUCK, "liar", 1);
        tanks.said(TRUCK, "friend", 1);
        assert_eq!(tanks.litres(TRUCK), 500, "it stays");
    }

    #[test]
    fn a_size_no_tank_has_is_not_heard() {
        let mut tanks = Tanks::default();
        for litres in [0, MAX_TANK_LITRES + 1] {
            tanks.said(TRUCK, "one", litres);
            tanks.said(TRUCK, "two", litres);
        }
        assert_eq!(tanks.litres(TRUCK), USUAL_LITRES);
    }
}
