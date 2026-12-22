// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources set of the place types and game systems, over the owner's switches: each rule
//! is one resource's, for one routing bucket or one player ([`Scope`]). What a player's game is
//! told is the owner's switch, then the rules of their bucket, then their own: a player's rule
//! beats their bucket's, a bucket's beats the owner's, and between two resources' rules of one
//! scope the later wins. A rule goes when its resource takes it back (`nil`) or stops, when its
//! player leaves, or when its bucket closes; the rule it had beaten counts again.

use super::Overrides;
use romevi_session::PlayerId;
use std::collections::{BTreeMap, BTreeSet};

/// Where a rule holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Scope {
    /// Every player in this routing bucket.
    Bucket(u32),
    /// This player alone.
    Player(PlayerId),
}

/// One resource's rule: on or off, and when it was set (a count, not a time).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rule {
    on: bool,
    set_at: u64,
}

/// Every resource's rules.
#[derive(Debug, Default)]
pub(crate) struct Rules {
    /// By scope, then by setting name, then by resource.
    rules: BTreeMap<Scope, BTreeMap<&'static str, BTreeMap<String, Rule>>>,
    /// How many rules were set so far: what tells the later of two apart.
    count: u64,
}

impl Rules {
    /// `resource` turns `name` on or off in `scope` (`Some`), or takes its rule back (`None`).
    /// Whether what the scope's games are told may have changed.
    pub(crate) fn set(
        &mut self,
        resource: &str,
        scope: Scope,
        name: &'static str,
        on: Option<bool>,
    ) -> bool {
        let before = self.of(scope).get(name).copied();
        match on {
            Some(on) => {
                self.count += 1;
                let rule = Rule {
                    on,
                    set_at: self.count,
                };
                self.rules
                    .entry(scope)
                    .or_default()
                    .entry(name)
                    .or_default()
                    .insert(resource.to_owned(), rule);
            }
            None => self.take_back(resource, scope, name),
        }
        self.of(scope).get(name).copied() != before
    }

    /// `resource`'s rule for `name` in `scope` goes, and what is left empty with it.
    fn take_back(&mut self, resource: &str, scope: Scope, name: &str) {
        let Some(names) = self.rules.get_mut(&scope) else {
            return;
        };
        if let Some(by_resource) = names.get_mut(name) {
            by_resource.remove(resource);
            if by_resource.is_empty() {
                names.remove(name);
            }
        }
        if names.is_empty() {
            self.rules.remove(&scope);
        }
    }

    /// What `scope`'s rules say, by setting name: the latest rule of each name.
    pub(crate) fn of(&self, scope: Scope) -> Overrides {
        let Some(names) = self.rules.get(&scope) else {
            return Overrides::new();
        };
        names
            .iter()
            .filter_map(|(name, by_resource)| {
                let latest = by_resource.values().max_by_key(|rule| rule.set_at)?;
                Some((*name, latest.on))
            })
            .collect()
    }

    /// What a game of `player`, in `bucket`, is told over the owner's switches: their bucket's
    /// rules with their own laid over them.
    pub(crate) fn for_player(&self, player: PlayerId, bucket: u32) -> Overrides {
        let mut told = self.of(Scope::Bucket(bucket));
        told.extend(self.of(Scope::Player(player)));
        told
    }

    /// `resource` stopped: its rules go. The scopes whose rules changed.
    pub(crate) fn stopped(&mut self, resource: &str) -> BTreeSet<Scope> {
        let mut changed = BTreeSet::new();
        let owned: Vec<(Scope, &'static str)> = self
            .rules
            .iter()
            .flat_map(|(scope, names)| {
                names
                    .iter()
                    .filter(|(_, by_resource)| by_resource.contains_key(resource))
                    .map(|(name, _)| (*scope, *name))
            })
            .collect();
        for (scope, name) in owned {
            if self.set(resource, scope, name, None) {
                changed.insert(scope);
            }
        }
        changed
    }

    /// Every rule of `scope` goes: its player left, or its bucket closed.
    pub(crate) fn forget(&mut self, scope: Scope) {
        self.rules.remove(&scope);
    }
}

#[cfg(test)]
mod tests;
