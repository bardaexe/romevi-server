// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's relationship table followed in this game: what the game has asked for the plan
//! (`relations`), and its steps run. What the game had of a feeling is read with
//! `GET_RELATIONSHIP_BETWEEN_PEDS` from a member of each group here: the local player for
//! `PLAYER`, a copy the server put in the group, or one of the game's own peds in it.

use std::collections::{BTreeMap, BTreeSet};

use romevi_game::pools::{self, Census};
use serde_json::{Value, json};

use crate::game::census::Population;
use crate::game::native;
use crate::game::{Game, entity as handle};

use super::copies::Peds;
use super::relations::{Look, Step};

/// The game's relationship group of the local player, kept by the frame's player-group step.
const PLAYER_GROUP: &str = "PLAYER";
/// The most of the game's own peds read for their group in one plan: a crowd is not read
/// whole every census.
const MEMBERS_READ: usize = 64;

/// Once a frame: the server's table followed when it changed, or, when a census came this
/// frame, when a feeling still waits for what the game had.
pub(super) fn relate(game: &Game, peds: &mut Peds, population: Option<&Population>) {
    let wanted = peds.relations.clone().unwrap_or_default();
    let census = population.and_then(|population| population.peds.as_ref().ok());
    let waits = census.is_some() && peds.related.waiting();
    if !peds.related.changed(&wanted) && !waits {
        return;
    }
    let copies = copies_in_groups(peds);
    let occupied: BTreeSet<u32> = copies.iter().map(|(group, _)| *group).collect();
    let mut look = GameLook {
        game,
        copies,
        census,
        members: None,
    };
    let steps = peds.related.plan(&wanted, &occupied, &mut look);
    run(game, &steps);
}

/// Everything this game applied put back, and the groups it added removed: after the copies
/// went (the session ended, or the player is out of the server's world).
pub(super) fn take_back(game: &Game, peds: &mut Peds) {
    let steps = peds.related.end();
    run(game, &steps);
}

/// The groups the server put the copies in, with each copy's ped.
fn copies_in_groups(peds: &Peds) -> Vec<(u32, u128)> {
    peds.copies
        .values()
        .filter_map(|copy| {
            let group = copy.applied.as_ref()?.group;
            (group != 0).then_some((group, copy.body.live()?))
        })
        .collect()
}

/// The plan's steps, run in their order.
fn run(game: &Game, steps: &[Step]) {
    for step in steps {
        match *step {
            Step::Add(group) => {
                game.run(native!("ADD_RELATIONSHIP_GROUP"), &[json!(group)]);
            }
            Step::Set {
                relation: value,
                group,
                other,
            }
            | Step::PutBack {
                before: value,
                group,
                other,
            } => {
                game.run(
                    native!("SET_RELATIONSHIP_BETWEEN_GROUPS"),
                    &[json!(value), json!(group), json!(other)],
                );
            }
            Step::Remove(group) => {
                game.run(native!("REMOVE_RELATIONSHIP_GROUP"), &[json!(group)]);
            }
        }
    }
}

/// The game as the plan asks it.
struct GameLook<'a> {
    game: &'a Game,
    /// The copies' groups and peds.
    copies: Vec<(u32, u128)>,
    /// This frame's census of the game's peds, when one came.
    census: Option<&'a Census>,
    /// A member of each group here, found the first time a feeling is read.
    members: Option<BTreeMap<u32, Value>>,
}

impl Look for GameLook<'_> {
    fn has(&mut self, group: u32) -> bool {
        self.game
            .bool(native!("_IS_RELATIONSHIP_GROUP_ADDED"), &[json!(group)])
    }

    fn feeling(&mut self, group: u32, other: u32) -> Option<u8> {
        let members = self.members.get_or_insert_with(|| {
            let mut members = BTreeMap::new();
            find_members(self.game, &self.copies, self.census, &mut members);
            members
        });
        let (ped, target) = (members.get(&group)?, members.get(&other)?);
        let relation = self.game.int(
            native!("GET_RELATIONSHIP_BETWEEN_PEDS"),
            &[ped.clone(), target.clone()],
        )?;
        u8::try_from(relation).ok()
    }
}

/// A ped of each group here: the local player for `PLAYER`, then the copies, then the game's
/// own peds of the census (at most [`MEMBERS_READ`] of them).
fn find_members(
    game: &Game,
    copies: &[(u32, u128)],
    census: Option<&Census>,
    members: &mut BTreeMap<u32, Value>,
) {
    if let Some(ped) = game.ped() {
        members.insert(romevi_natives::joaat(PLAYER_GROUP), ped);
    }
    for (group, guid) in copies {
        members.entry(*group).or_insert_with(|| handle(*guid));
    }
    let Some(census) = census else { return };
    for found in census.found.iter().take(MEMBERS_READ) {
        // SAFETY: from the peds' frame step, inside the framework's script scope on the
        // game's main thread; `found` is live (this frame's census found it).
        let value =
            unsafe { romevi_game::hooks::entity_value(game.image(), found.address, pools::PED) };
        let Some(ped) = value.map(handle) else {
            continue;
        };
        let group = game.int(
            native!("GET_PED_RELATIONSHIP_GROUP_HASH"),
            std::slice::from_ref(&ped),
        );
        if let Some(group) = group.and_then(|group| u32::try_from(group).ok()) {
            members.entry(group).or_insert(ped);
        }
    }
}
