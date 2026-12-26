// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The models of the game's own population the server knows: those the games of enough accounts
//! proposed for the streets. Every game's streets are filled from the same traffic and people, so
//! an ordinary model is known soon after a server's first players; nothing has to be listed.
use std::collections::{BTreeMap, BTreeSet};

use super::tanks::Tanks;
use crate::config::{Setting, Takes, Value, place};
use crate::world::checks::Check;

/// The setting that says what a proposal of a model not known gets.
pub(crate) const MODEL_CHECK: &str = "unknown_model_check";
/// The setting that says how many accounts make a model known.
pub(crate) const PLAYERS: &str = "known_model_players";
/// How many, unless the owner sets it, and the most that may be set.
const DEFAULT_PLAYERS: usize = 3;
const MAX_PLAYERS: usize = 16;
/// Models one account may propose first; more of its are not counted.
const MAX_PER_ACCOUNT: usize = 1024;
/// Models kept in all.
const MAX_MODELS: usize = 8192;

/// The settings of the models games may bring into the shared world.
pub(crate) const MODEL_SETTINGS: &[Setting] = &[
    Setting::live(
        MODEL_CHECK,
        place("world", "unknown_model_check"),
        Check::TAKES,
        Value::Word("log"),
        module_path!(),
    ),
    Setting::live(
        PLAYERS,
        place("world", "known_model_players"),
        Takes::Whole(0, MAX_PLAYERS as u64, " players"),
        Value::Whole(DEFAULT_PLAYERS as u64),
        module_path!(),
    ),
];

/// The owner's rules of the models games may bring into the shared world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ModelRules {
    /// What a proposal of a model not known gets.
    pub(crate) check: Check,
    /// How many accounts make a model known; 0: every model is.
    pub(crate) players: usize,
}

impl Default for ModelRules {
    fn default() -> Self {
        Self {
            check: Check::default(),
            players: DEFAULT_PLAYERS,
        }
    }
}

/// Which accounts' games proposed each model.
#[derive(Debug, Default)]
pub(crate) struct KnownModels {
    seen: BTreeMap<u64, BTreeSet<String>>,
    /// How many models each account is counted for.
    accounts: BTreeMap<String, usize>,
    /// How much each vehicle's tank takes, as the players' games agree.
    pub(crate) tanks: Tanks,
}

impl KnownModels {
    /// The game of `account` proposed `model`: whether that is news to keep.
    pub(crate) fn see(&mut self, model: u64, account: &str) -> bool {
        let counted = self.accounts.get(account).copied().unwrap_or(0);
        let room = self.seen.contains_key(&model) || self.seen.len() < MAX_MODELS;
        if counted >= MAX_PER_ACCOUNT || !room {
            return false;
        }
        let accounts = self.seen.entry(model).or_default();
        if accounts.len() >= MAX_PLAYERS || !accounts.insert(account.to_owned()) {
            return false;
        }
        self.accounts.insert(account.to_owned(), counted + 1);
        true
    }

    /// Whether `model` is known when `players` accounts make it so. Everything is while fewer
    /// accounts than that ever played here.
    pub(crate) fn known(&self, model: u64, players: usize) -> bool {
        self.accounts.len() < players
            || self.seen.get(&model).map_or(0, |accounts| accounts.len()) >= players
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_is_known_once_enough_accounts_proposed_it() {
        let mut models = KnownModels::default();
        assert!(models.known(7, 3), "too few played here to say");
        assert!(models.see(7, "one"));
        assert!(!models.see(7, "one"), "counted once an account");
        assert!(models.see(7, "two"));
        assert!(models.known(7, 3) && models.known(8, 3), "two accounts");
        assert!(models.see(8, "three"));
        assert!(!models.known(7, 3) && !models.known(8, 3));
        assert!(models.see(7, "three"));
        assert!(models.known(7, 3) && !models.known(8, 3));
        assert!(models.known(8, 0), "0 turns it off");
        assert!(models.known(8, 1) && !models.known(9, 1));
    }

    #[test]
    fn one_account_is_counted_for_so_many_models() {
        let mut models = KnownModels::default();
        for model in 1..=MAX_PER_ACCOUNT as u64 {
            assert!(models.see(model, "one"));
        }
        assert!(!models.see(1_000_000, "one"));
        assert!(models.see(1_000_000, "two"));
    }
}
