// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The default respawn as the world decides it: when, for whom, and what ends the wait.
use std::time::{Duration, Instant};

use romevi_session::PlayerId;

use super::tests::world;
use crate::world::World;
use crate::world::features::rules::Scope;
use crate::world::respawns::{Place, Rule, SYSTEM};
use crate::world::routing::Sky;

const ONE: PlayerId = PlayerId::new(1);
const POINT: Place = Place {
    position: [500.0, 0.0, 20.0],
    heading: 1.0,
};

fn rule(on: bool) -> Rule {
    Rule {
        on,
        after: Duration::from_secs(8),
        points: vec![POINT],
    }
}

/// Player 1, killed at `now`.
fn dead(now: Instant) -> World<()> {
    let mut world = world(&[(1, [0.0, 0.0, 10.0]), (2, [5.0, 0.0, 10.0])], now);
    world.set_player_health(ONE, 0.0, now).unwrap();
    assert!(world.anyone_fallen());
    assert!(world.respawns_due(&rule(true), now).is_empty());
    world
}

#[test]
fn only_the_dead_come_back_and_once() {
    let now = Instant::now();
    assert!(!world(&[(1, [0.0; 3])], now).anyone_fallen());
    let mut world = dead(now);
    let over = now + Duration::from_secs(8);
    assert_eq!(world.respawns_due(&rule(true), over), [(ONE, POINT)]);
    assert!(world.respawns_due(&rule(true), over).is_empty());
}

#[test]
fn one_who_dies_right_after_coming_back_comes_back_again() {
    let now = Instant::now();
    let mut world = dead(now);
    let over = now + Duration::from_secs(8);
    assert_eq!(world.respawns_due(&rule(true), over), [(ONE, POINT)]);
    // Spawned and dead again before anyone looked.
    world.despawned(ONE);
    let spawn = romevi_session::Transform::new(POINT.position, POINT.heading).unwrap();
    assert!(world.placed(ONE, spawn, over));
    world.set_player_health(ONE, 0.0, over).unwrap();
    assert!(world.respawns_due(&rule(true), over).is_empty());
    let again = over + Duration::from_secs(8);
    assert_eq!(world.respawns_due(&rule(true), again), [(ONE, POINT)]);
}

#[test]
fn a_resource_s_spawn_ends_the_wait() {
    let now = Instant::now();
    let mut world = dead(now);
    world.despawned(ONE);
    let over = now + Duration::from_secs(60);
    assert!(world.respawns_due(&rule(true), over).is_empty());
}

#[test]
fn a_player_s_rule_wins_over_the_owner_s() {
    let now = Instant::now();
    let mut world = dead(now);
    let over = now + Duration::from_secs(8);
    let scope = Scope::Player(ONE);
    let sky = (Sky::NOON, now);
    world
        .set_game_system("mode", (scope, SYSTEM, Some(false)), sky)
        .unwrap();
    assert!(
        world.respawns_due(&rule(true), over).is_empty(),
        "off for them"
    );
    world
        .set_game_system("mode", (scope, SYSTEM, Some(true)), sky)
        .unwrap();
    let on = over + Duration::from_secs(8);
    assert_eq!(world.respawns_due(&rule(false), on), [(ONE, POINT)]);
}

#[test]
fn one_whose_connection_dropped_waits_for_their_return() {
    let now = Instant::now();
    let mut world = dead(now);
    world.seats.get_mut(&ONE).unwrap().left = Some(now);
    let over = now + Duration::from_secs(20);
    assert!(world.respawns_due(&rule(true), over).is_empty());
    let epoch = world.world_epoch;
    let seat = world.seats.get_mut(&ONE).unwrap();
    seat.restart((), 7, over);
    assert!(
        world.respawns_due(&rule(true), over).is_empty(),
        "not in free roam yet"
    );
    world.seats.get_mut(&ONE).unwrap().loaded = Some(epoch);
    assert_eq!(world.respawns_due(&rule(true), over), [(ONE, POINT)]);
}
