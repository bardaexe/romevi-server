// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The weapon in a player's hand as the world's rules keep it: the first report is the start, a
//! change is told once with the one before, a despawn starts afresh, a seat taken back does not
//! tell again, and a spectator or a player out of the world is not heard.
use std::time::{Duration, Instant};

use romevi_session::state::{Packed, Sync};
use romevi_session::{Combat, PlayerId, Transform};
use serde_json::{Value, json};

use super::tests::{moment, world};
use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::Lifetimes;
use crate::world::fights::held::{HELD_CHANGES_BURST, PLAYER_HELD_WEAPON_CHANGED};
use crate::world::spectators::Feed;
use crate::world::sync::SyncRules;

const ONE: PlayerId = PlayerId::new(1);
/// Two made-up weapon keys, no weapon of the game's: what the tests' game reports in hand.
const PISTOL: u32 = 0x0000_1111;
const KNIFE: u32 = 0x0000_2222;
/// A living player's health, in the game's units.
const HEALTH: u16 = 200;

/// A pose at the origin, alive and holding `weapon`.
fn holding(weapon: u32) -> Transform {
    Transform::new([0.0; 3], 0.0)
        .unwrap()
        .with_combat(Some(Combat {
            weapon,
            health: HEALTH,
            max_health: HEALTH,
            aim: None,
        }))
        .unwrap()
}

/// Player 1's last accepted pose holds `weapon`.
fn hold(world: &mut World<()>, weapon: u32) {
    let motion = world.players.get_mut(&ONE).unwrap().motion.as_mut();
    motion.unwrap().transform = Some(holding(weapon));
}

/// Player 1 holds `weapon` at `now`, and their sync is settled: what the resources heard, as
/// (weapon, previous).
fn report(world: &mut World<()>, weapon: u32, now: Instant) -> Vec<(Value, Value)> {
    hold(world, weapon);
    changes(&world.settle_held(ONE, moment(now)))
}

fn changes(decisions: &Decisions) -> Vec<(Value, Value)> {
    decisions
        .resources
        .iter()
        .filter(|(_, event)| event.name == PLAYER_HELD_WEAPON_CHANGED)
        .map(|(player, event)| {
            assert_eq!(event.args[0], json!(player));
            (event.args[1].clone(), event.args[2].clone())
        })
        .collect()
}

#[test]
fn the_first_report_is_the_start_and_each_change_is_told_once() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    assert_eq!(world.held_weapon(ONE), None, "before any report");
    assert!(report(&mut world, PISTOL, now).is_empty());
    assert_eq!(world.held_weapon(ONE), Some(PISTOL));
    assert!(report(&mut world, PISTOL, now).is_empty(), "the same again");
    assert_eq!(
        report(&mut world, KNIFE, now),
        [(json!(KNIFE), json!(PISTOL))]
    );
    assert_eq!(report(&mut world, 0, now), [(Value::Null, json!(KNIFE))]);
    assert_eq!(world.held_weapon(ONE), None, "0 reads as none");
}

#[test]
fn forty_flips_in_a_second_tell_the_allowance_and_the_last_one_after() {
    let start = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], start);
    report(&mut world, PISTOL, start);
    let mut told = Vec::new();
    for flip in 0..40u64 {
        let weapon = if flip % 2 == 0 { KNIFE } else { PISTOL };
        told.extend(report(&mut world, weapon, start));
    }
    told.extend(report(&mut world, 0, start));
    assert_eq!(
        told.len(),
        HELD_CHANGES_BURST as usize,
        "the burst, then none"
    );
    let later = start + Duration::from_secs(1);
    let after = report(&mut world, 0, later);
    assert_eq!(after.len(), 1, "the last state is told");
    assert_eq!(after[0].0, Value::Null);
    assert!(report(&mut world, 0, later).is_empty());
}

#[test]
fn a_despawn_starts_afresh_and_a_seat_taken_back_keeps_what_was_told() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    report(&mut world, PISTOL, now);
    world.seats.get_mut(&ONE).unwrap().restart((), 7, now);
    world.seats.get_mut(&ONE).unwrap().loaded = Some(world.world_epoch);
    assert!(report(&mut world, PISTOL, now).is_empty(), "not told again");
    world.despawned(ONE);
    assert_eq!(world.held_weapon(ONE), None);
    world.players.get_mut(&ONE).unwrap().motion = Some(romevi_session::Motion {
        sequence: 0,
        transform: None,
    });
    assert!(report(&mut world, KNIFE, now).is_empty(), "a new start");
    assert_eq!(world.held_weapon(ONE), Some(KNIFE));
}

#[test]
fn a_spectator_and_a_player_out_of_the_world_are_not_heard() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [5.0, 0.0, 0.0])], now);
    report(&mut world, PISTOL, now);
    let feed = Feed::Player(PlayerId::new(2));
    world.spectate(ONE, "arena", feed, false).unwrap();
    assert!(report(&mut world, KNIFE, now).is_empty());
    assert_eq!(world.held_weapon(ONE), None, "nil while they spectate");
    world.seats.get_mut(&ONE).unwrap().loaded = None;
    world.stop_spectating(ONE, "arena").unwrap();
    assert!(report(&mut world, KNIFE, now).is_empty());
    assert_eq!(world.held_weapon(ONE), None, "nil out of the world");
    world.seats.get_mut(&ONE).unwrap().left = Some(now);
    assert_eq!(world.held_weapon(ONE), None, "nil once they left");
}

#[test]
fn a_sync_settles_the_weapon_in_hand() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let seat = world.seats.get_mut(&ONE).unwrap();
    seat.motion.authorize_teleport(holding(PISTOL), now);
    let mut sequence = 1;
    let mut sync = |world: &mut World<()>, weapon: u32, now: Instant| {
        sequence += 1;
        let sync = Sync {
            epoch: world.world_epoch,
            sequence,
            ack: 0,
            base: 0,
            sample: Some(Packed::pack(holding(weapon))),
            reports: Vec::new(),
        };
        let synced = world
            .take_sync(ONE, &sync, moment(now), SyncRules::default(), || {
                Lifetimes::default()
            })
            .unwrap();
        changes(&synced.decisions)
    };
    assert!(sync(&mut world, PISTOL, now).is_empty());
    let later = now + Duration::from_millis(50);
    assert_eq!(
        sync(&mut world, KNIFE, later),
        [(json!(KNIFE), json!(PISTOL))]
    );
}
