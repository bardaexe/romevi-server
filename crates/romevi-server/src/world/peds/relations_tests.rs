// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The relationship table's owners: who holds a feeling, what goes when a resource stops, the
//! groups known by hash only and the group no resource may use.

use romevi_session::order::{Order, Relationships};

use super::relations::{FeelingRefusal, Relations, reserved};
use crate::world::entities::Refusal;

/// How a resource feels about another group in these tests: hate.
const HATE: u8 = 5;
/// Like.
const LIKE: u8 = 2;
/// A made-up hash of one of the game's own groups.
const GAME_GROUP: u32 = 0x1234_5678;

fn hash(name: &str) -> u32 {
    romevi_natives::joaat(name)
}

fn table(relations: &Relations) -> Relationships {
    let Order::Relationships(table) = relations.order() else {
        panic!("not the relationships order");
    };
    table
}

#[test]
fn a_feeling_another_resource_set_is_refused_naming_it() {
    let mut relations = Relations::default();
    let (guards, _) = relations.add("guards", "compound").unwrap();
    let pair = (guards, hash("PLAYER"));
    assert_eq!(relations.set(pair, Some(HATE), "compound"), Ok(true));
    assert_eq!(
        relations.set(pair, Some(LIKE), "racing"),
        Err(FeelingRefusal::Held("compound".into()))
    );
    assert_eq!(
        relations.set(pair, None, "racing"),
        Err(FeelingRefusal::Held("compound".into()))
    );
    assert_eq!(relations.feeling(guards, hash("PLAYER")), Some(HATE));
    // Its own resource changes and clears it.
    assert_eq!(relations.set(pair, Some(LIKE), "compound"), Ok(true));
    assert_eq!(relations.set(pair, Some(LIKE), "compound"), Ok(false));
    assert_eq!(relations.set(pair, None, "compound"), Ok(true));
    // Cleared, anyone may set it.
    assert_eq!(relations.set(pair, Some(LIKE), "racing"), Ok(true));
}

#[test]
fn a_stopped_resource_s_feelings_and_groups_go() {
    let mut relations = Relations::default();
    let (guards, _) = relations.add("guards", "compound").unwrap();
    let (racers, _) = relations.add("racers", "racing").unwrap();
    relations.add("guards", "racing").unwrap();
    relations
        .set((guards, racers), Some(HATE), "compound")
        .unwrap();
    relations
        .set((racers, guards), Some(LIKE), "racing")
        .unwrap();
    assert!(relations.stopped("compound"));
    assert_eq!(relations.feeling(guards, racers), None);
    assert_eq!(relations.feeling(racers, guards), Some(LIKE));
    // The guards stay: racing added them too, and its feeling names them.
    assert!(relations.groups.contains_key(&guards));
    assert!(relations.stopped("racing"));
    assert!(relations.groups.is_empty() && relations.pairs.is_empty());
    assert!(!relations.stopped("racing"), "nothing left to change");
}

#[test]
fn an_empty_table_is_an_order_too() {
    let mut relations = Relations::default();
    assert_eq!(table(&relations).relations, []);
    let (guards, _) = relations.add("guards", "compound").unwrap();
    relations
        .set((guards, hash("PLAYER")), Some(HATE), "compound")
        .unwrap();
    assert_eq!(
        table(&relations).relations,
        [(HATE, guards, hash("PLAYER"))]
    );
    relations.stopped("compound");
    let empty = table(&relations);
    assert!(empty.groups.is_empty() && empty.relations.is_empty());
}

#[test]
fn a_group_named_by_its_hash_is_kept_without_a_name() {
    let mut relations = Relations::default();
    assert_eq!(relations.add_hash(GAME_GROUP, "gangs"), Ok(true));
    assert_eq!(relations.add_hash(GAME_GROUP, "gangs"), Ok(false));
    assert_eq!(table(&relations).groups[&GAME_GROUP], "");
    // PLAYER is every game's: not kept.
    assert_eq!(relations.add_hash(hash("PLAYER"), "gangs"), Ok(false));
    assert_eq!(
        relations.add("PLAYER", "gangs"),
        Ok((hash("player"), false))
    );
    assert_eq!(relations.groups.len(), 1);
    // Named later, it has the name.
    let (guards, _) = relations.add("guards", "compound").unwrap();
    assert_eq!(relations.add_hash(guards, "gangs"), Ok(false));
    assert_eq!(relations.groups[&guards].name, "guards");
    relations.stopped("gangs");
    assert!(!relations.groups.contains_key(&GAME_GROUP));
    assert!(relations.groups.contains_key(&guards), "compound added it");
}

#[test]
fn the_group_of_other_players_is_no_resource_s() {
    let other_players = hash("romevi_other_players");
    assert!(reserved(other_players));
    let mut relations = Relations::default();
    assert_eq!(
        relations.add("romevi_other_players", "x"),
        Err(Refusal::State)
    );
    assert_eq!(
        relations.add("ROMEVI_OTHER_PLAYERS", "x"),
        Err(Refusal::State)
    );
    assert_eq!(relations.add_hash(other_players, "x"), Err(Refusal::State));
    for pair in [
        (other_players, hash("PLAYER")),
        (hash("PLAYER"), other_players),
    ] {
        assert_eq!(
            relations.set(pair, Some(HATE), "x"),
            Err(FeelingRefusal::Refused(Refusal::State))
        );
    }
    assert!(relations.groups.is_empty() && relations.pairs.is_empty());
}
