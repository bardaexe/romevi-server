// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The relationship plan against a made-up game: feelings put back when cleared, changed or at
//! the session's end, a feeling that waits for what the game had, and the groups this game
//! added removed once.

use std::collections::{BTreeMap, BTreeSet};

use super::relations::{Applied, Look, NO_RELATION, Step, Wanted};

/// A made-up group of the game's own (a gang's).
const GANG: u32 = 0x0000_1001;
/// A made-up group a resource made, which the game does not have.
const GUARDS: u32 = 0x0000_2002;
/// A made-up group of the game's own named by its hash, which the game does not have.
const UNKNOWN: u32 = 0x0000_3003;
/// The local player's group, made up too: it is the game's own.
const PLAYER: u32 = 0x0000_4004;
/// The game's numbers for neutral, hate and like.
const NEUTRAL: u8 = 3;
const HATE: u8 = 5;
const LIKE: u8 = 2;

/// A game's relationship groups, the feelings between them, and which groups have a member here.
#[derive(Default)]
struct Game {
    groups: BTreeSet<u32>,
    feelings: BTreeMap<(u32, u32), u8>,
    members: BTreeSet<u32>,
    removed: Vec<u32>,
}

impl Game {
    /// A game with the gang and the player's group, the gang neutral to players, both here.
    fn story() -> Self {
        let mut game = Game::default();
        game.groups.extend([GANG, PLAYER]);
        game.members.extend([GANG, PLAYER]);
        game.feelings.insert((GANG, PLAYER), NEUTRAL);
        game
    }

    fn run(&mut self, steps: &[Step]) {
        for step in steps {
            match *step {
                Step::Add(group) => {
                    self.groups.insert(group);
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
                    self.feelings.insert((group, other), value);
                }
                Step::Remove(group) => {
                    assert!(self.groups.remove(&group), "removed twice: {group:X}");
                    self.removed.push(group);
                }
            }
        }
    }
}

impl Look for Game {
    fn has(&mut self, group: u32) -> bool {
        self.groups.contains(&group)
    }

    fn feeling(&mut self, group: u32, other: u32) -> Option<u8> {
        (self.members.contains(&group) && self.members.contains(&other)).then(|| {
            let feeling = self.feelings.get(&(group, other));
            feeling.copied().unwrap_or(NO_RELATION)
        })
    }
}

fn wanted(groups: &[(u32, bool)], pairs: &[(u8, u32, u32)]) -> Wanted {
    Wanted {
        groups: groups.to_vec(),
        pairs: pairs.to_vec(),
    }
}

/// Plan for `wanted` with no copy in any group, and run it.
fn follow(applied: &mut Applied, game: &mut Game, wanted: &Wanted) -> Vec<Step> {
    let steps = applied.plan(wanted, &BTreeSet::new(), game);
    game.run(&steps);
    steps
}

#[test]
fn a_cleared_feeling_is_put_back_as_the_game_had_it() {
    let (mut game, mut applied) = (Game::story(), Applied::default());
    let hate = wanted(&[(GANG, false)], &[(HATE, GANG, PLAYER)]);
    follow(&mut applied, &mut game, &hate);
    assert_eq!(game.feelings[&(GANG, PLAYER)], HATE);
    assert!(!applied.waiting(), "nothing waits");
    let steps = follow(&mut applied, &mut game, &Wanted::default());
    assert_eq!(
        steps,
        [Step::PutBack {
            before: NEUTRAL,
            group: GANG,
            other: PLAYER
        }]
    );
    assert_eq!(game.feelings[&(GANG, PLAYER)], NEUTRAL);
    assert!(game.groups.contains(&GANG), "the game's own group stays");
}

#[test]
fn a_changed_table_keeps_what_the_game_had_before() {
    let (mut game, mut applied) = (Game::story(), Applied::default());
    game.feelings.insert((PLAYER, GANG), NEUTRAL);
    follow(
        &mut applied,
        &mut game,
        &wanted(&[], &[(HATE, GANG, PLAYER)]),
    );
    follow(
        &mut applied,
        &mut game,
        &wanted(&[], &[(LIKE, GANG, PLAYER)]),
    );
    assert_eq!(game.feelings[&(GANG, PLAYER)], LIKE);
    // Another feeling in its place: the first is put back as before the server's first.
    follow(
        &mut applied,
        &mut game,
        &wanted(&[], &[(HATE, PLAYER, GANG)]),
    );
    assert_eq!(game.feelings[&(GANG, PLAYER)], NEUTRAL);
    assert_eq!(game.feelings[&(PLAYER, GANG)], HATE);
}

#[test]
fn the_session_s_end_puts_back_and_removes_what_this_game_added_once() {
    let (mut game, mut applied) = (Game::story(), Applied::default());
    let table = wanted(
        &[(GUARDS, true), (UNKNOWN, false)],
        &[(HATE, GANG, PLAYER), (HATE, GUARDS, PLAYER)],
    );
    let steps = follow(&mut applied, &mut game, &table);
    assert!(steps.contains(&Step::Add(GUARDS)) && steps.contains(&Step::Add(UNKNOWN)));
    let steps = applied.end();
    game.run(&steps);
    assert_eq!(game.feelings[&(GANG, PLAYER)], NEUTRAL);
    assert_eq!(game.feelings[&(GUARDS, PLAYER)], NO_RELATION);
    // The group the server named is removed; one of the game's own is never.
    assert_eq!(game.removed, [GUARDS]);
    assert_eq!(
        steps.last(),
        Some(&Step::Remove(GUARDS)),
        "after the put-backs"
    );
    assert!(applied.end().is_empty(), "once");
    assert!(applied.changed(&table), "applied again in a new session");
}

#[test]
fn a_feeling_between_the_game_s_groups_waits_for_what_it_had() {
    let (mut game, mut applied) = (Game::story(), Applied::default());
    game.members.remove(&GANG);
    let hate = wanted(&[], &[(HATE, GANG, PLAYER)]);
    assert!(follow(&mut applied, &mut game, &hate).is_empty());
    assert!(applied.waiting(), "it waits");
    game.members.insert(GANG);
    follow(&mut applied, &mut game, &hate);
    assert_eq!(game.feelings[&(GANG, PLAYER)], HATE);
    assert!(!applied.waiting());
    follow(&mut applied, &mut game, &Wanted::default());
    assert_eq!(game.feelings[&(GANG, PLAYER)], NEUTRAL);
}

#[test]
fn a_feeling_with_an_added_group_is_set_at_once() {
    let (mut game, mut applied) = (Game::default(), Applied::default());
    let steps = follow(
        &mut applied,
        &mut game,
        &wanted(&[(GUARDS, true)], &[(HATE, GUARDS, PLAYER)]),
    );
    assert_eq!(
        steps,
        [
            Step::Add(GUARDS),
            Step::Set {
                relation: HATE,
                group: GUARDS,
                other: PLAYER
            }
        ]
    );
}

#[test]
fn an_added_group_goes_once_no_copy_is_in_it() {
    let (mut game, mut applied) = (Game::story(), Applied::default());
    let guards = wanted(&[(GUARDS, true)], &[(HATE, GUARDS, PLAYER)]);
    follow(&mut applied, &mut game, &guards);
    let occupied = BTreeSet::from([GUARDS]);
    let empty = Wanted::default();
    let steps = applied.plan(&empty, &occupied, &mut game);
    game.run(&steps);
    assert_eq!(game.feelings[&(GUARDS, PLAYER)], NO_RELATION);
    assert!(game.removed.is_empty(), "a copy is still in it");
    assert!(applied.waiting());
    follow(&mut applied, &mut game, &empty);
    assert_eq!(game.removed, [GUARDS]);
    assert!(!applied.waiting());
    assert!(follow(&mut applied, &mut game, &empty).is_empty());
    assert!(applied.end().is_empty(), "nothing left to take back");
}

#[test]
fn a_group_the_game_had_is_never_removed() {
    let (mut game, mut applied) = (Game::story(), Applied::default());
    // A resource made a group of the name of one the game has.
    follow(&mut applied, &mut game, &wanted(&[(GANG, true)], &[]));
    follow(&mut applied, &mut game, &Wanted::default());
    game.run(&applied.end());
    assert!(game.removed.is_empty());
}
