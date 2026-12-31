// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Cuffs: each resource's ask, the cuff bit while any asks, a stop taking its ask back, and the
//! other condition bits leaving it alone.
use std::time::Instant;

use romevi_session::entity::player_flag::{CUFFED, FROZEN, INVINCIBLE};
use romevi_session::order::{Condition, Order};
use romevi_session::{PlayerId, Transform};

use crate::world::rules::tests::world;

fn condition(flags: u8) -> Order {
    Order::Condition(Condition { flags })
}

#[test]
fn a_player_is_cuffed_while_any_resource_asks_and_their_game_hears_each_change_once() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0])], now);
    let one = PlayerId::new(1);
    let decisions = world.set_player_cuffed(one, "police", true).unwrap();
    assert_eq!(decisions.orders, [(one, condition(CUFFED))]);
    assert!(decisions.everyone.is_empty() && decisions.worlds.is_empty());
    assert!(world.player_cuffed(one));
    assert!(!world.player_cuffed(PlayerId::new(2)));
    // Asked again, or by a second resource: nothing to tell.
    let again = world.set_player_cuffed(one, "police", true).unwrap();
    assert!(again.orders.is_empty());
    let second = world.set_player_cuffed(one, "jail", true).unwrap();
    assert!(second.orders.is_empty());
    // One lets go: still cuffed, nothing told.
    let one_lets_go = world.set_player_cuffed(one, "police", false).unwrap();
    assert!(one_lets_go.orders.is_empty());
    assert!(world.player_cuffed(one));
    // The last lets go: one order, cuffs off.
    let last = world.set_player_cuffed(one, "jail", false).unwrap();
    assert_eq!(last.orders, [(one, condition(0))]);
    assert!(!world.player_cuffed(one));
    // Letting go of a player nobody cuffed tells nothing.
    let nothing = world.set_player_cuffed(one, "jail", false).unwrap();
    assert!(nothing.orders.is_empty());
}

#[test]
fn a_stopped_resource_takes_back_only_its_own_asks() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0])], now);
    let (one, two) = (PlayerId::new(1), PlayerId::new(2));
    world.set_player_cuffed(one, "police", true).unwrap();
    world.set_player_cuffed(one, "jail", true).unwrap();
    world.set_player_cuffed(two, "police", true).unwrap();
    world.set_player_condition(two, FROZEN, true).unwrap();
    let decisions = world.resource_stopped("police");
    // The first is still the jail's; the second is let go and stays frozen.
    assert_eq!(decisions.orders, [(two, condition(FROZEN))]);
    assert!(world.player_cuffed(one));
    assert!(!world.player_cuffed(two));
    // Another resource that never cuffed anyone changes nothing.
    assert!(world.resource_stopped("races").orders.is_empty());
    let jail = world.resource_stopped("jail");
    assert_eq!(jail.orders, [(one, condition(0))]);
}

#[test]
fn invincible_and_frozen_leave_the_cuffs_on_and_the_cuffs_leave_them() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let one = PlayerId::new(1);
    world.set_player_cuffed(one, "police", true).unwrap();
    let invincible = world.set_player_condition(one, INVINCIBLE, true).unwrap();
    assert_eq!(invincible.orders, [(one, condition(INVINCIBLE | CUFFED))]);
    let off = world.set_player_condition(one, INVINCIBLE, false).unwrap();
    assert_eq!(off.orders, [(one, condition(CUFFED))]);
    // The cuff bit given as a condition is no condition: it neither puts on nor takes off.
    assert!(
        world
            .set_player_condition(one, CUFFED, false)
            .unwrap()
            .orders
            .is_empty()
    );
    assert!(world.player_cuffed(one));
    world.set_player_cuffed(one, "police", false).unwrap();
    assert!(
        world
            .set_player_condition(one, CUFFED, true)
            .unwrap()
            .orders
            .is_empty()
    );
    assert!(!world.player_cuffed(one));
    world.set_player_condition(one, FROZEN, true).unwrap();
    let cuffed = world.set_player_cuffed(one, "police", true).unwrap();
    assert_eq!(cuffed.orders, [(one, condition(FROZEN | CUFFED))]);
}

#[test]
fn the_cuffs_stay_through_a_respawn_and_a_resume_and_a_new_push_stream_hears_them() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let one = PlayerId::new(1);
    world.set_player_cuffed(one, "police", true).unwrap();
    world.despawned(one);
    assert!(world.placed(one, Transform::new([2.0, 0.0, 0.0], 0.0).unwrap(), now));
    world.seats.get_mut(&one).unwrap().restart((), 7, now);
    assert_eq!(world.condition_order(one), Some(condition(CUFFED)));
    // The ask came through the restart too: letting go still lets go.
    let off = world.set_player_cuffed(one, "police", false).unwrap();
    assert_eq!(off.orders, [(one, condition(0))]);
    assert_eq!(world.condition_order(one), None);
}

#[test]
fn a_player_not_seated_is_refused_and_reads_as_not_cuffed() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let one = PlayerId::new(1);
    world.set_player_cuffed(one, "police", true).unwrap();
    world.remove(one);
    assert!(!world.player_cuffed(one));
    assert!(world.set_player_cuffed(one, "police", true).is_err());
    assert!(
        world
            .set_player_cuffed(PlayerId::new(9), "police", false)
            .is_err()
    );
}
