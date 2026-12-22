// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What running resources hold of the game's own world (its map parts, its scenery objects):
//! for each thing, the resources that changed it and what each wants, the latest last.
//!
//! The latest holder's wish is what every game shows. A resource that lets go, or stops, leaves
//! the one before it in charge; when the last holder lets go, the thing is given back, and each
//! game puts it as it was before the server first changed it (the game knows that, the server
//! does not). Pure: the callers tell the games what [`Outcome`] says.
use std::collections::BTreeMap;

/// What games are to be told after a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Outcome<V> {
    /// What shows did not change.
    Kept,
    /// It shows this now.
    Shows(V),
    /// No resource holds it any more: back to the game's own.
    GivenBack,
}

/// The server's book is full: it keeps no new thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Full;

/// The things held, each with its holders in the order they last changed it.
#[derive(Debug)]
pub(super) struct Holds<K, V> {
    held: BTreeMap<K, Vec<(String, V)>>,
}

impl<K, V> Default for Holds<K, V> {
    fn default() -> Self {
        Self {
            held: BTreeMap::new(),
        }
    }
}

impl<K: Ord + Clone, V: Clone + PartialEq> Holds<K, V> {
    /// What `key` shows as resources hold it; none when no running resource does.
    pub(super) fn get(&self, key: &K) -> Option<&V> {
        self.held.get(key)?.last().map(|(_, value)| value)
    }

    /// Every held thing and what it shows.
    pub(super) fn shown(&self) -> Vec<(K, V)> {
        self.held
            .iter()
            .filter_map(|(key, holders)| Some((key.clone(), holders.last()?.1.clone())))
            .collect()
    }

    /// Resource `resource` wants `key` to show `value`: it becomes the latest holder. [`Full`]
    /// when `key` is new and `limit` things are held already.
    pub(super) fn hold(
        &mut self,
        resource: &str,
        key: K,
        value: V,
        limit: usize,
    ) -> Result<Outcome<V>, Full> {
        if !self.held.contains_key(&key) && self.held.len() >= limit {
            return Err(Full);
        }
        let before = self.get(&key).cloned();
        let holders = self.held.entry(key).or_default();
        holders.retain(|(holder, _)| holder != resource);
        holders.push((resource.to_owned(), value.clone()));
        Ok(if before.as_ref() == Some(&value) {
            Outcome::Kept
        } else {
            Outcome::Shows(value)
        })
    }

    /// Resource `resource` lets go of `key`; none when it did not hold it.
    pub(super) fn release(&mut self, resource: &str, key: &K) -> Option<Outcome<V>> {
        let holders = self.held.get_mut(key)?;
        let before = holders.last()?.1.clone();
        let count = holders.len();
        holders.retain(|(holder, _)| holder != resource);
        if holders.len() == count {
            return None;
        }
        let Some((_, now)) = holders.last() else {
            self.held.remove(key);
            return Some(Outcome::GivenBack);
        };
        Some(if *now == before {
            Outcome::Kept
        } else {
            Outcome::Shows(now.clone())
        })
    }

    /// Resource `resource` stopped: it lets go of everything it held. The things whose showing
    /// changed, and how.
    pub(super) fn stopped(&mut self, resource: &str) -> Vec<(K, Outcome<V>)> {
        let keys: Vec<K> = self
            .held
            .iter()
            .filter(|(_, holders)| holders.iter().any(|(holder, _)| holder == resource))
            .map(|(key, _)| key.clone())
            .collect();
        keys.into_iter()
            .filter_map(|key| {
                let outcome = self.release(resource, &key)?;
                (outcome != Outcome::Kept).then_some((key, outcome))
            })
            .collect()
    }
}
