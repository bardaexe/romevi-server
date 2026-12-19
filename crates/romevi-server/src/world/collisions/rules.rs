// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The holds, and each game's answer.

use std::collections::{BTreeMap, BTreeSet};

use romevi_session::order::{Order, PassThrough};

/// The most pairs held on the server, all resources together: what a game is told stays small.
pub(crate) const MAX_PAIRS: usize = 4096;

/// The players resources made pass through each other, and what each game was told last.
#[derive(Debug, Default)]
pub(crate) struct Collisions {
    /// Players who pass through every other player, by the resources holding it.
    everyone: BTreeMap<u64, BTreeSet<String>>,
    /// Pairs of players (the lower id first) who pass through each other, by the resources
    /// holding them.
    pairs: BTreeMap<(u64, u64), BTreeSet<String>>,
    /// What each game was told last.
    told: BTreeMap<u64, PassThrough>,
}

/// Why a pair was not held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// A player and themselves: always together.
    Same,
    /// [`MAX_PAIRS`] are held already.
    Limit,
}

/// A pair's key: the lower id first.
fn pair(one: u64, other: u64) -> (u64, u64) {
    (one.min(other), one.max(other))
}

/// `resource` holds `key` in `holds` (`held`) or lets go; an entry nobody holds goes.
fn hold<K: Ord>(holds: &mut BTreeMap<K, BTreeSet<String>>, key: K, resource: &str, held: bool) {
    if held {
        holds.entry(key).or_default().insert(resource.to_owned());
    } else if let Some(by) = holds.get_mut(&key) {
        by.remove(resource);
        if by.is_empty() {
            holds.remove(&key);
        }
    }
}

impl Collisions {
    /// Resource `resource` makes `player` pass through every other player (`through`), or lets
    /// go.
    pub(crate) fn set_everyone(&mut self, player: u64, resource: &str, through: bool) {
        hold(&mut self.everyone, player, resource, through);
    }

    /// Resource `resource` makes `one` and `other` pass through each other (`through`), or lets
    /// go.
    pub(crate) fn set_pair(
        &mut self,
        one: u64,
        other: u64,
        resource: &str,
        through: bool,
    ) -> Result<(), Refused> {
        if one == other {
            return Err(Refused::Same);
        }
        let key = pair(one, other);
        if through && !self.pairs.contains_key(&key) && self.pairs.len() >= MAX_PAIRS {
            return Err(Refused::Limit);
        }
        hold(&mut self.pairs, key, resource, through);
        Ok(())
    }

    /// Whether a resource makes `player` pass through every other player.
    pub(crate) fn passes_everyone(&self, player: u64) -> bool {
        self.everyone.contains_key(&player)
    }

    /// Whether `one` and `other` pass through each other: their pair is held, or either passes
    /// through everyone.
    pub(crate) fn passes(&self, one: u64, other: u64) -> bool {
        one != other
            && (self.pairs.contains_key(&pair(one, other))
                || self.passes_everyone(one)
                || self.passes_everyone(other))
    }

    /// What `viewer`'s game is to apply: every other player, or the ones it passes through.
    fn view(&self, viewer: u64) -> PassThrough {
        if self.passes_everyone(viewer) {
            return PassThrough {
                everyone: true,
                players: Vec::new(),
            };
        }
        let mut players: BTreeSet<u64> = self.everyone.keys().copied().collect();
        for (one, other) in self.pairs.keys() {
            if *one == viewer {
                players.insert(*other);
            } else if *other == viewer {
                players.insert(*one);
            }
        }
        players.remove(&viewer);
        PassThrough {
            everyone: false,
            players: players.into_iter().collect(),
        }
    }

    /// The games of `games` whose answer changed since they were last told, with the order
    /// each is to get.
    pub(crate) fn changes(&mut self, games: impl IntoIterator<Item = u64>) -> Vec<(u64, Order)> {
        let mut orders = Vec::new();
        for game in games {
            let now = self.view(game);
            let before = self.told.get(&game).cloned().unwrap_or_default();
            if now != before {
                self.told.insert(game, now.clone());
                orders.push((game, Order::PassThrough(now)));
            }
        }
        orders
    }

    /// `game`'s player was spawned: their game is told its answer when there is one, or when it
    /// was told one before (a game that reconnected starts with none).
    pub(crate) fn spawned(&mut self, game: u64) -> Option<Order> {
        let now = self.view(game);
        let before = self.told.insert(game, now.clone());
        let nothing = PassThrough::default();
        (now != nothing || before.is_some_and(|before| before != nothing))
            .then_some(Order::PassThrough(now))
    }

    /// `player` left: every hold on them goes, and what their game was told.
    pub(crate) fn left(&mut self, player: u64) {
        self.everyone.remove(&player);
        self.pairs
            .retain(|(one, other), _| *one != player && *other != player);
        self.told.remove(&player);
    }

    /// Resource `resource` stopped: its holds go.
    pub(crate) fn stopped(&mut self, resource: &str) {
        let gone = |by: &mut BTreeSet<String>| {
            by.remove(resource);
            !by.is_empty()
        };
        self.everyone.retain(|_, by| gone(by));
        self.pairs.retain(|_, by| gone(by));
    }
}
