// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::keep::{Character, Outcome, Ranks, TRY_FOR};

/// The player's first character and the one a skin makes.
const FIRST: u128 = 0x11;
const SKIN: u128 = 0x22;
/// The rank the game gives every attribute of a new character, in these tests.
const OWN: i64 = 50;
/// A frame's length.
const FRAME: Duration = Duration::from_millis(16);

/// A game whose ranks are kept per ped; it refuses the first `refuse` sets.
#[derive(Default)]
struct FakeGame {
    ped: Option<u128>,
    ranks: BTreeMap<(u128, u8), i64>,
    refuse: u32,
    sets: Vec<(u128, u8, u8)>,
    resets: Vec<(u128, u8)>,
}

impl Character for FakeGame {
    fn ped(&mut self) -> Option<u128> {
        self.ped
    }

    fn rank(&mut self, ped: u128, attribute: u8) -> Option<i64> {
        Some(*self.ranks.get(&(ped, attribute)).unwrap_or(&OWN))
    }

    fn set(&mut self, ped: u128, attribute: u8, rank: u8) {
        self.sets.push((ped, attribute, rank));
        if self.refuse > 0 {
            self.refuse -= 1;
            return;
        }
        self.ranks.insert((ped, attribute), i64::from(rank));
    }

    fn reset(&mut self, ped: u128, attribute: u8) {
        self.resets.push((ped, attribute));
        self.ranks.remove(&(ped, attribute));
    }
}

fn game() -> FakeGame {
    FakeGame {
        ped: Some(FIRST),
        ..FakeGame::default()
    }
}

#[test]
fn nothing_kept_asks_the_game_nothing() {
    let (mut ranks, mut game, now) = (Ranks::default(), game(), Instant::now());
    ranks.told(Vec::new(), now);
    assert_eq!(ranks.frame(&mut game, now), Outcome::Nothing);
    ranks.ended();
    assert_eq!(ranks.frame(&mut game, now), Outcome::Nothing);
    assert!(game.sets.is_empty() && game.resets.is_empty());
}

#[test]
fn ranks_are_put_on_until_the_game_reads_them_back() {
    let (mut ranks, mut game, now) = (Ranks::default(), game(), Instant::now());
    game.refuse = 2;
    ranks.told(vec![(31, 80)], now);
    assert_eq!(ranks.frame(&mut game, now), Outcome::Nothing);
    assert_eq!(ranks.frame(&mut game, now + FRAME), Outcome::Nothing);
    assert_eq!(ranks.frame(&mut game, now + FRAME * 2), Outcome::Nothing);
    assert_eq!(ranks.frame(&mut game, now + FRAME * 3), Outcome::Settled);
    assert_eq!(game.sets.len(), 3);
    assert_eq!(ranks.frame(&mut game, now + FRAME * 4), Outcome::Nothing);
    assert_eq!(game.sets.len(), 3, "settled: no more sets");
}

#[test]
fn a_game_that_never_takes_a_rank_is_given_up_on() {
    let (mut ranks, mut game, now) = (Ranks::default(), game(), Instant::now());
    game.refuse = u32::MAX;
    ranks.told(vec![(31, 80)], now);
    assert_eq!(ranks.frame(&mut game, now), Outcome::Nothing);
    assert_eq!(ranks.frame(&mut game, now + TRY_FOR), Outcome::Nothing);
    assert_eq!(
        ranks.frame(&mut game, now + TRY_FOR + FRAME),
        Outcome::GaveUp
    );
    let sets = game.sets.len();
    assert_eq!(ranks.frame(&mut game, now + TRY_FOR * 2), Outcome::Nothing);
    assert_eq!(game.sets.len(), sets);
}

#[test]
fn a_new_character_is_given_the_ranks_again() {
    let (mut ranks, mut game, now) = (Ranks::default(), game(), Instant::now());
    ranks.told(vec![(31, 80)], now);
    ranks.frame(&mut game, now);
    assert_eq!(ranks.frame(&mut game, now + FRAME), Outcome::Settled);
    game.ped = Some(SKIN);
    let later = now + TRY_FOR * 3;
    ranks.frame(&mut game, later);
    assert_eq!(ranks.frame(&mut game, later + FRAME), Outcome::Settled);
    assert_eq!(game.ranks.get(&(SKIN, 31)), Some(&80));
    // No character for a while (a respawn): nothing asked, nothing lost.
    game.ped = None;
    assert_eq!(ranks.frame(&mut game, later + FRAME * 2), Outcome::Nothing);
}

#[test]
fn a_rank_the_server_drops_and_the_session_s_end_give_back_the_rank_from_before() {
    let (mut ranks, mut game, now) = (Ranks::default(), game(), Instant::now());
    game.ranks.insert((FIRST, 30), 20);
    ranks.told(vec![(30, 90), (31, 80)], now);
    ranks.frame(&mut game, now);
    ranks.frame(&mut game, now + FRAME);
    ranks.told(vec![(31, 80)], now + FRAME * 2);
    ranks.frame(&mut game, now + FRAME * 2);
    assert_eq!(
        game.ranks.get(&(FIRST, 30)),
        Some(&20),
        "the rank from before"
    );
    ranks.ended();
    ranks.frame(&mut game, now + FRAME * 3);
    assert_eq!(game.ranks.get(&(FIRST, 31)), Some(&OWN));
    assert!(game.resets.is_empty(), "the game gave a rank for each");
    assert_eq!(ranks.frame(&mut game, now + FRAME * 4), Outcome::Nothing);
}

/// A game that gives no rank before a set: the give-back is the game's default.
struct Unread(FakeGame);

impl Character for Unread {
    fn ped(&mut self) -> Option<u128> {
        self.0.ped()
    }

    fn rank(&mut self, ped: u128, attribute: u8) -> Option<i64> {
        self.0.ranks.get(&(ped, attribute)).copied()
    }

    fn set(&mut self, ped: u128, attribute: u8, rank: u8) {
        self.0.set(ped, attribute, rank);
    }

    fn reset(&mut self, ped: u128, attribute: u8) {
        self.0.reset(ped, attribute);
    }
}

#[test]
fn a_rank_with_none_from_before_goes_back_to_the_game_s_default() {
    let (mut ranks, mut game, now) = (Ranks::default(), Unread(game()), Instant::now());
    ranks.told(vec![(7, 10)], now);
    ranks.frame(&mut game, now);
    ranks.ended();
    ranks.frame(&mut game, now + FRAME);
    assert_eq!(game.0.resets, vec![(FIRST, 7)]);
}
