// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's rounds kept in step with the server's, against a quiver of our own.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::order::Ammo;
use romevi_session::packet::ToServer;

use super::keep::{CALM, Keeper, POLL_EVERY, Quiver, TOLD_AGAIN};

const PISTOL: u32 = 1;
const NINE: u32 = 9;

/// A player with a pistol, and the rounds the game has for them.
#[derive(Default)]
struct Fake {
    rounds: BTreeMap<u32, u32>,
}

impl Quiver for Fake {
    fn in_hand(&mut self) -> Option<u32> {
        Some(PISTOL)
    }

    fn type_of(&mut self, weapon: u32) -> Option<u32> {
        (weapon == PISTOL).then_some(NINE)
    }

    fn rounds(&mut self, ammo: u32) -> Option<u32> {
        Some(self.rounds.get(&ammo).copied().unwrap_or(0))
    }

    fn set(&mut self, ammo: u32, rounds: u32) {
        self.rounds.insert(ammo, rounds);
    }

    fn no_endless(&mut self) {}
}

impl Fake {
    fn nine(&mut self) -> &mut u32 {
        self.rounds.entry(NINE).or_default()
    }
}

fn opening(rounds: i32) -> Ammo {
    Ammo {
        fresh: true,
        types: vec![(NINE, rounds)],
        ..Ammo::default()
    }
}

/// A session that started with `rounds`, whatever the game had.
fn started(rounds: i32, now: Instant) -> (Keeper, Fake) {
    let (mut keeper, mut game) = (Keeper::default(), Fake::default());
    *game.nine() = 500;
    assert!(keeper.frame(&mut game, false, now).is_empty());
    keeper.told(opening(rounds));
    let said = keeper.frame(&mut game, true, now);
    let pistol = ToServer::AmmoType {
        weapon: PISTOL,
        ammo: NINE,
    };
    assert_eq!(said, [pistol]);
    assert_eq!(*game.nine(), rounds as u32, "nothing came along");
    (keeper, game)
}

#[test]
fn shots_the_server_hears_of_are_neither_gains_nor_losses() {
    let start = Instant::now();
    let (mut keeper, mut game) = started(30, start);
    let mut now = start;
    for shot in 1..=10 {
        now += Duration::from_millis(100);
        assert_eq!(keeper.pulled(PISTOL, now), shot);
        // The game's count follows a frame later.
        assert!(keeper.frame(&mut game, true, now).is_empty());
        *game.nine() -= 1;
        assert!(keeper.frame(&mut game, true, now).is_empty());
    }
    now += CALM + POLL_EVERY;
    assert!(keeper.frame(&mut game, true, now).is_empty());
    assert_eq!(*game.nine(), 20);
}

#[test]
fn a_shot_the_game_counted_before_it_was_heard_of_is_no_loss() {
    let start = Instant::now();
    let (mut keeper, mut game) = started(30, start);
    let mut now = start + POLL_EVERY;
    // The count is read in the very frame of the shot, and the shot is heard of after it.
    *game.nine() = 29;
    assert!(keeper.frame(&mut game, true, now).is_empty());
    keeper.pulled(PISTOL, now);
    for _ in 0..8 {
        now += POLL_EVERY;
        assert!(keeper.frame(&mut game, true, now).is_empty());
    }
}

#[test]
fn an_order_for_more_than_the_game_holds_is_told_again_once_the_server_listens() {
    let start = Instant::now();
    let (mut keeper, mut game) = started(30, start);
    keeper.told(Ammo {
        types: vec![(NINE, 170)],
        ..Ammo::default()
    });
    assert!(keeper.frame(&mut game, true, start).is_empty());
    // The most the game has of them.
    *game.nine() = 100;
    let full = ToServer::AmmoReport {
        ammo: NINE,
        rounds: 100,
    };
    let mut told = Vec::new();
    let mut now = start;
    while now < start + 3 * TOLD_AGAIN {
        now += POLL_EVERY;
        let said = keeper.frame(&mut game, true, now);
        told.extend(said.into_iter().map(|said| (said, now)));
    }
    let [(first, at), (second, later)] = &told[..] else {
        panic!("told {told:?}");
    };
    assert_eq!((first, second), (&full, &full));
    assert!(*later - *at >= TOLD_AGAIN);
}

#[test]
fn what_the_game_s_world_gives_and_takes_is_told_once() {
    let start = Instant::now();
    let (mut keeper, mut game) = started(30, start);
    *game.nine() += 12;
    let gained = ToServer::AmmoGained {
        ammo: NINE,
        rounds: 12,
    };
    let now = start + POLL_EVERY;
    assert_eq!(keeper.frame(&mut game, true, now), [gained]);
    let now = now + POLL_EVERY;
    assert!(keeper.frame(&mut game, true, now).is_empty());
    *game.nine() = 5;
    let lost = ToServer::AmmoReport {
        ammo: NINE,
        rounds: 5,
    };
    let now = now + POLL_EVERY;
    assert!(
        keeper.frame(&mut game, true, now).is_empty(),
        "it may be a shot's"
    );
    let now = now + POLL_EVERY;
    assert_eq!(keeper.frame(&mut game, true, now), [lost]);
    let now = now + POLL_EVERY;
    assert!(keeper.frame(&mut game, true, now).is_empty());
}

#[test]
fn a_gain_while_firing_is_told_beyond_the_shots_not_counted_yet() {
    let start = Instant::now();
    let (mut keeper, mut game) = started(30, start);
    let now = start + POLL_EVERY;
    keeper.pulled(PISTOL, now);
    keeper.pulled(PISTOL, now);
    // 20 more, and the game has taken one of the two shots.
    *game.nine() = 49;
    let gained = |rounds| ToServer::AmmoGained { ammo: NINE, rounds };
    assert_eq!(keeper.frame(&mut game, true, now), [gained(19)]);
    *game.nine() = 48;
    let now = now + CALM + POLL_EVERY;
    assert_eq!(keeper.frame(&mut game, true, now), [gained(1)]);
}

#[test]
fn the_server_changes_the_rounds_by_so_many_whatever_was_fired_since() {
    let start = Instant::now();
    let (mut keeper, mut game) = started(30, start);
    let now = start + POLL_EVERY;
    keeper.pulled(PISTOL, now);
    *game.nine() -= 1;
    let by = |rounds| Ammo {
        weapons: vec![(PISTOL, rounds)],
        ..Ammo::default()
    };
    keeper.told(by(10));
    assert!(keeper.frame(&mut game, true, now).is_empty());
    assert_eq!(*game.nine(), 39);
    keeper.told(by(-100));
    assert!(keeper.frame(&mut game, true, now).is_empty());
    assert_eq!(*game.nine(), 0);
}

#[test]
fn a_spawn_puts_back_what_the_player_had() {
    let start = Instant::now();
    let (mut keeper, mut game) = started(30, start);
    let now = start + POLL_EVERY;
    assert!(keeper.frame(&mut game, false, now).is_empty());
    // The new character comes with rounds of its own; an order came meanwhile.
    *game.nine() = 250;
    keeper.told(Ammo {
        types: vec![(NINE, 5)],
        ..Ammo::default()
    });
    assert!(keeper.frame(&mut game, true, now).is_empty());
    assert_eq!(*game.nine(), 35);
}

#[test]
fn a_launch_and_its_shot_are_one_round_and_pulls_count_on() {
    let start = Instant::now();
    let (mut keeper, mut game) = started(30, start);
    keeper.pulled(PISTOL, start);
    keeper.launched(PISTOL, start);
    *game.nine() = 29;
    let now = start + CALM + POLL_EVERY;
    assert!(keeper.frame(&mut game, true, now).is_empty());
    for _ in 0..254 {
        keeper.pulled(PISTOL, now);
    }
    assert_eq!(keeper.last_pull(), 255);
    assert_eq!(keeper.pulled(PISTOL, now), 1, "never 0, which says nothing");
}

#[test]
fn nothing_is_told_before_the_server_opened() {
    let now = Instant::now();
    let (mut keeper, mut game) = (Keeper::default(), Fake::default());
    *game.nine() = 40;
    let said = keeper.frame(&mut game, true, now);
    assert_eq!(said.len(), 1, "what the pistol takes alone");
    assert!(keeper.frame(&mut game, true, now + POLL_EVERY).is_empty());
    assert_eq!(*game.nine(), 40);
}

#[test]
fn the_next_session_hears_again_which_rounds_a_weapon_takes() {
    let told = || {
        super::with(|state| {
            let mut quiver = Fake::default();
            let said = state.keeper.frame(&mut quiver, true, Instant::now());
            said.iter()
                .any(|packet| matches!(packet, ToServer::AmmoType { .. }))
        })
    };
    super::clear();
    assert!(told());
    assert!(!told(), "once a session");
    super::clear();
    assert!(told());
    super::clear();
}
