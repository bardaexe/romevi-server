// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What to do with the game's relationship groups to follow the server's table, planned
//! without the game: it answers what it has ([`Look`]), the plan says what to run ([`Step`]).
//!
//! - A group the table names is added when the game does not have it; only one this game
//!   added, and the server named (a resource's, not one of the game's own known by its hash),
//!   is removed again.
//! - Before a feeling between two groups the game already had is set, what the game had is
//!   read (from a member of each group here); the feeling waits until it can be read. A feeling
//!   with a group this game added had nothing before: it is set at once, and put back as none.
//! - A feeling the table does not name any more is put back as the game had it. A group it
//!   does not name is removed once no copy is in it and no feeling set names it; when the
//!   session ends, after the copies are gone, everything is put back and removed.
use std::collections::{BTreeMap, BTreeSet};

/// The game's relation for none: what a feeling with a group this game added had before.
pub(super) const NO_RELATION: u8 = 255;
/// The highest relation the game has (hate): a reading above it (but none) is not one.
const MAX_RELATION: u8 = 5;

/// The server's relationship table as this game applies it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Wanted {
    /// Each group's hash, and whether the server has a name for it (a resource's group, not
    /// one of the game's own named by its hash).
    pub(super) groups: Vec<(u32, bool)>,
    /// `(relation, group, other)`: how `group` feels about `other`.
    pub(super) pairs: Vec<(u8, u32, u32)>,
}

/// What the game has, asked while planning.
pub(super) trait Look {
    /// Whether the game has group `group` already.
    fn has(&mut self, group: u32) -> bool;
    /// How `group` feels about `other` in the game now; none when it cannot be read (no
    /// member of each group here).
    fn feeling(&mut self, group: u32, other: u32) -> Option<u8>;
}

/// One thing to run in the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// `ADD_RELATIONSHIP_GROUP`.
    Add(u32),
    /// `SET_RELATIONSHIP_BETWEEN_GROUPS` with the server's relation.
    Set {
        relation: u8,
        group: u32,
        other: u32,
    },
    /// `SET_RELATIONSHIP_BETWEEN_GROUPS` with what the game had before.
    PutBack { before: u8, group: u32, other: u32 },
    /// `REMOVE_RELATIONSHIP_GROUP`.
    Remove(u32),
}

/// A feeling this game set, and what the game had before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pair {
    relation: u8,
    before: u8,
}

/// What this game applied of the server's table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Applied {
    /// The table last planned for.
    table: Option<Wanted>,
    /// Groups the game had, or this game added but must not remove.
    kept: BTreeSet<u32>,
    /// Groups this game added: removed once the table does not name them.
    added: BTreeSet<u32>,
    /// `(group, other)` → the feeling set.
    pairs: BTreeMap<(u32, u32), Pair>,
    /// A feeling still waits for what the game had, or a group to be removed.
    waiting: bool,
}

impl Applied {
    /// Whether `wanted` is not the table last planned for.
    pub(super) fn changed(&self, wanted: &Wanted) -> bool {
        self.table.as_ref() != Some(wanted)
    }

    /// Whether a feeling still waits for what the game had, or a group to be removed.
    pub(super) fn waiting(&self) -> bool {
        self.waiting
    }

    /// What to run to follow `wanted`, with the copies in the groups `occupied`.
    pub(super) fn plan(
        &mut self,
        wanted: &Wanted,
        occupied: &BTreeSet<u32>,
        look: &mut impl Look,
    ) -> Vec<Step> {
        let mut steps = self.put_back_unwanted(wanted);
        self.waiting = self.forget_groups(wanted, occupied, &mut steps);
        self.add_groups(wanted, look, &mut steps);
        self.waiting |= self.set_pairs(wanted, look, &mut steps);
        self.table = Some(wanted.clone());
        steps
    }

    /// Everything put back and every group this game added removed: the session ended, or
    /// the player left the server's world. The copies are gone already.
    pub(super) fn end(&mut self) -> Vec<Step> {
        let mut steps = self.put_back_unwanted(&Wanted::default());
        steps.extend(
            std::mem::take(&mut self.added)
                .into_iter()
                .map(Step::Remove),
        );
        *self = Self::default();
        steps
    }

    /// The feelings `wanted` does not name any more, put back.
    fn put_back_unwanted(&mut self, wanted: &Wanted) -> Vec<Step> {
        let named: BTreeSet<(u32, u32)> = wanted
            .pairs
            .iter()
            .map(|(_, group, other)| (*group, *other))
            .collect();
        let mut steps = Vec::new();
        self.pairs.retain(|&(group, other), pair| {
            let keep = named.contains(&(group, other));
            if !keep {
                let before = pair.before;
                steps.push(Step::PutBack {
                    before,
                    group,
                    other,
                });
            }
            keep
        });
        steps
    }

    /// The groups `wanted` does not name forgotten; one this game added removed once no copy
    /// is in it and no feeling set names it. Whether one still waits to be removed.
    fn forget_groups(
        &mut self,
        wanted: &Wanted,
        occupied: &BTreeSet<u32>,
        steps: &mut Vec<Step>,
    ) -> bool {
        let named: BTreeSet<u32> = wanted.groups.iter().map(|(hash, _)| *hash).collect();
        self.kept.retain(|group| named.contains(group));
        let used: BTreeSet<u32> = self
            .pairs
            .keys()
            .flat_map(|(group, other)| [*group, *other])
            .collect();
        let mut waits = false;
        self.added.retain(|group| {
            if named.contains(group) {
                return true;
            }
            if occupied.contains(group) || used.contains(group) {
                waits = true;
                return true;
            }
            steps.push(Step::Remove(*group));
            false
        });
        waits
    }

    /// The groups `wanted` names that are new here: added when the game does not have them.
    fn add_groups(&mut self, wanted: &Wanted, look: &mut impl Look, steps: &mut Vec<Step>) {
        for &(group, named) in &wanted.groups {
            if self.kept.contains(&group) || self.added.contains(&group) {
                continue;
            }
            if look.has(group) {
                self.kept.insert(group);
                continue;
            }
            steps.push(Step::Add(group));
            if named {
                self.added.insert(group);
            } else {
                self.kept.insert(group);
            }
        }
    }

    /// The feelings `wanted` names, set when new or changed. Whether one waits for what the
    /// game had.
    fn set_pairs(&mut self, wanted: &Wanted, look: &mut impl Look, steps: &mut Vec<Step>) -> bool {
        let mut waits = false;
        for &(relation, group, other) in &wanted.pairs {
            if let Some(pair) = self.pairs.get_mut(&(group, other)) {
                if pair.relation != relation {
                    pair.relation = relation;
                    steps.push(Step::Set {
                        relation,
                        group,
                        other,
                    });
                }
                continue;
            }
            let Some(before) = self.before(group, other, look) else {
                waits = true;
                continue;
            };
            self.pairs.insert((group, other), Pair { relation, before });
            steps.push(Step::Set {
                relation,
                group,
                other,
            });
        }
        waits
    }

    /// What the game had of `group`'s feeling about `other`: none with a group this game
    /// added; otherwise read, when it is a relation.
    fn before(&self, group: u32, other: u32, look: &mut impl Look) -> Option<u8> {
        if self.added.contains(&group) || self.added.contains(&other) {
            return Some(NO_RELATION);
        }
        look.feeling(group, other)
            .filter(|relation| *relation <= MAX_RELATION || *relation == NO_RELATION)
    }
}
