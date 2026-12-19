// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Holds by resource, each game's answer, stops and leaves.

use super::rules::MAX_PAIRS;
use super::*;
use romevi_session::order::{Order, PassThrough};

/// What `games` are told now, as `(game, everyone, players)`.
fn told(rules: &mut Collisions, games: &[u64]) -> Vec<(u64, bool, Vec<u64>)> {
    rules
        .changes(games.iter().copied())
        .into_iter()
        .map(|(game, order)| match order {
            Order::PassThrough(PassThrough { everyone, players }) => (game, everyone, players),
            other => panic!("not a pass-through order: {other:?}"),
        })
        .collect()
}

#[test]
fn a_pair_is_told_to_its_two_games_and_held_until_every_resource_lets_go() {
    let mut rules = Collisions::default();
    let games = [1, 2, 3];
    rules.set_pair(1, 2, "race", true).unwrap();
    rules.set_pair(2, 1, "zone", true).unwrap();
    assert!(rules.passes(1, 2) && rules.passes(2, 1) && !rules.passes(1, 3));
    assert_eq!(
        told(&mut rules, &games),
        [(1, false, vec![2]), (2, false, vec![1])]
    );
    // Nothing changed: nothing is told again.
    assert!(told(&mut rules, &games).is_empty());
    // One resource lets go; the other still holds.
    rules.set_pair(1, 2, "race", false).unwrap();
    assert!(rules.passes(1, 2));
    assert!(told(&mut rules, &games).is_empty());
    rules.set_pair(1, 2, "zone", false).unwrap();
    assert!(!rules.passes(1, 2));
    assert_eq!(
        told(&mut rules, &games),
        [(1, false, vec![]), (2, false, vec![])]
    );
    assert_eq!(rules.set_pair(4, 4, "race", true), Err(Refused::Same));
}

#[test]
fn a_player_against_everyone_is_told_to_every_game() {
    let mut rules = Collisions::default();
    let games = [1, 2, 3];
    rules.set_everyone(2, "zone", true);
    assert!(rules.passes_everyone(2) && rules.passes(1, 2) && rules.passes(2, 3));
    assert!(!rules.passes(1, 3));
    assert_eq!(
        told(&mut rules, &games),
        [(1, false, vec![2]), (2, true, vec![]), (3, false, vec![2])]
    );
    // A pair beside it does not change player 2's answer.
    rules.set_pair(2, 3, "race", true).unwrap();
    assert!(told(&mut rules, &games).is_empty());
}

#[test]
fn a_stopped_resource_and_a_player_who_leaves_take_their_holds() {
    let mut rules = Collisions::default();
    let games = [1, 2, 3];
    rules.set_everyone(1, "zone", true);
    rules.set_pair(2, 3, "race", true).unwrap();
    told(&mut rules, &games);
    rules.stopped("zone");
    assert!(!rules.passes_everyone(1) && rules.passes(2, 3));
    assert_eq!(
        told(&mut rules, &games),
        [(1, false, vec![]), (2, false, vec![3]), (3, false, vec![2])]
    );
    rules.left(3);
    assert!(!rules.passes(2, 3));
    assert_eq!(told(&mut rules, &[1, 2]), [(2, false, vec![])]);
}

#[test]
fn a_game_spawned_is_told_its_answer_once_there_is_one() {
    let mut rules = Collisions::default();
    // Nothing held, never told: nothing to say.
    assert_eq!(rules.spawned(1), None);
    rules.set_everyone(2, "zone", true);
    assert_eq!(
        rules.spawned(1),
        Some(Order::PassThrough(PassThrough {
            everyone: false,
            players: vec![2],
        }))
    );
    // Spawned again (a respawn, or a game that reconnected): told again.
    assert!(rules.spawned(1).is_some());
    rules.set_everyone(2, "zone", false);
    // Told before, nothing now: told that it is nothing.
    assert_eq!(
        rules.spawned(1),
        Some(Order::PassThrough(PassThrough::default()))
    );
    assert_eq!(rules.spawned(1), None);
}

#[test]
fn the_server_holds_a_bounded_number_of_pairs() {
    let mut rules = Collisions::default();
    for other in 1..=MAX_PAIRS as u64 {
        rules.set_pair(0, other, "many", true).unwrap();
    }
    let past = MAX_PAIRS as u64 + 1;
    assert_eq!(rules.set_pair(0, past, "many", true), Err(Refused::Limit));
    // A pair held already can still be held by another resource, and let go.
    assert_eq!(rules.set_pair(0, 1, "other", true), Ok(()));
    assert_eq!(rules.set_pair(0, past, "many", false), Ok(()));
}
