// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The relationship groups resources added, and how one feels about another. Each feeling is
//! the resource's that set it, and each group the resources' that added or named it: what a
//! resource set ends when it stops, and a feeling another resource holds is not changed.
use std::collections::{BTreeMap, BTreeSet};

use romevi_session::order::{Order, Relationships};

use crate::world::entities::Refusal;
use crate::world::peds::{MAX_GROUP_NAME, MAX_GROUPS, MAX_RELATIONS};

/// The group every game puts other players' stand-ins in (romevi-client's `world::others`):
/// the games' own, never a resource's.
const OTHER_PLAYERS_GROUP: &str = "romevi_other_players";
/// The game's group of the local player, which every game has: never added.
const PLAYER_GROUP: &str = "PLAYER";

/// A relationship group resources added.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Group {
    /// The name the game adds it by; empty for a group named by its hash only (one of the
    /// game's own).
    pub name: String,
    /// The resources that added or named it: it goes when the last of them stops and no
    /// feeling names it.
    pub users: BTreeSet<String>,
}

/// How one group feels about another, as a resource set it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Feeling {
    /// 0 companion to 5 hate, or the game's none (255).
    pub relation: u8,
    /// The resource that set it: only it changes or clears it.
    pub owner: String,
}

/// Why a feeling was not set or cleared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FeelingRefusal {
    /// A value or group that may not be used, or the server's limit.
    Refused(Refusal),
    /// Another resource, this one, set that feeling.
    Held(String),
}

/// The relationship groups resources added, and how one feels about another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Relations {
    /// Groups by hash.
    pub groups: BTreeMap<u32, Group>,
    /// (group, other) → how `group` feels about `other`.
    pub pairs: BTreeMap<(u32, u32), Feeling>,
}

/// Whether `hash` is the group of other players' stand-ins, which no resource may use.
pub(crate) fn reserved(hash: u32) -> bool {
    hash == romevi_natives::joaat(OTHER_PLAYERS_GROUP)
}

impl Relations {
    /// The order every game gets: the whole table, also when it is empty (what a game applied
    /// is then put back).
    pub(crate) fn order(&self) -> Order {
        Order::Relationships(Relationships {
            groups: self
                .groups
                .iter()
                .map(|(hash, group)| (*hash, group.name.clone()))
                .collect(),
            relations: self
                .pairs
                .iter()
                .map(|((group, other), feeling)| (feeling.relation, *group, *other))
                .collect(),
        })
    }

    /// Resource `resource` adds group `name`: its hash, and whether the table changed.
    pub(crate) fn add(&mut self, name: &str, resource: &str) -> Result<(u32, bool), Refusal> {
        if name.is_empty()
            || name.len() > MAX_GROUP_NAME
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(Refusal::State);
        }
        let hash = romevi_natives::joaat(name);
        let changed = self.use_group(hash, name, resource)?;
        Ok((hash, changed))
    }

    /// Resource `resource` names group `hash`, one of the game's own it may not know the name
    /// of: whether the table changed.
    pub(crate) fn add_hash(&mut self, hash: u32, resource: &str) -> Result<bool, Refusal> {
        self.use_group(hash, "", resource)
    }

    /// Group `hash` kept for `resource`, by `name` when it has one: whether the table changed.
    /// `PLAYER` is every game's and is not kept.
    fn use_group(&mut self, hash: u32, name: &str, resource: &str) -> Result<bool, Refusal> {
        if reserved(hash) {
            return Err(Refusal::State);
        }
        if hash == romevi_natives::joaat(PLAYER_GROUP) {
            return Ok(false);
        }
        let new = !self.groups.contains_key(&hash);
        if new && self.groups.len() >= MAX_GROUPS {
            return Err(Refusal::Limit);
        }
        let group = self.groups.entry(hash).or_default();
        group.users.insert(resource.to_owned());
        // A group first named by its hash gets its name when a resource adds it by name.
        let named = group.name.is_empty() && !name.is_empty();
        if named {
            group.name = name.to_owned();
        }
        Ok(new || named)
    }

    /// Resource `resource` sets how `group` feels about `other` (`None`: clears it): whether
    /// the table changed. A feeling another resource set is refused, naming it.
    pub(crate) fn set(
        &mut self,
        (group, other): (u32, u32),
        relation: Option<u8>,
        resource: &str,
    ) -> Result<bool, FeelingRefusal> {
        if reserved(group) || reserved(other) {
            return Err(FeelingRefusal::Refused(Refusal::State));
        }
        if let Some(held) = self.pairs.get(&(group, other))
            && held.owner != resource
        {
            return Err(FeelingRefusal::Held(held.owner.clone()));
        }
        let Some(relation) = relation else {
            return Ok(self.pairs.remove(&(group, other)).is_some());
        };
        if self.pairs.len() >= MAX_RELATIONS && !self.pairs.contains_key(&(group, other)) {
            return Err(FeelingRefusal::Refused(Refusal::Limit));
        }
        let feeling = Feeling {
            relation,
            owner: resource.to_owned(),
        };
        Ok(self.pairs.insert((group, other), feeling.clone()) != Some(feeling))
    }

    /// How `group` feels about `other`, as a resource set it.
    pub(crate) fn feeling(&self, group: u32, other: u32) -> Option<u8> {
        self.pairs
            .get(&(group, other))
            .map(|feeling| feeling.relation)
    }

    /// Resource `resource` stopped: the feelings it set go, and so do the groups nobody else
    /// added and no feeling names. Whether the table changed.
    pub(crate) fn stopped(&mut self, resource: &str) -> bool {
        let pairs = self.pairs.len();
        self.pairs.retain(|_, feeling| feeling.owner != resource);
        let named: BTreeSet<u32> = self
            .pairs
            .keys()
            .flat_map(|(group, other)| [*group, *other])
            .collect();
        let groups = self.groups.len();
        for group in self.groups.values_mut() {
            group.users.remove(resource);
        }
        self.groups
            .retain(|hash, group| !group.users.is_empty() || named.contains(hash));
        self.pairs.len() != pairs || self.groups.len() != groups
    }
}
