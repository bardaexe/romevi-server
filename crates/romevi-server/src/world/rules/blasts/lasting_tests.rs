// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Fires a resource keeps burning for a time: lit for the games near and for those that come
//! later, put out when they end, within the limits.
use std::time::{Duration, Instant};

use romevi_session::order::Order;
use romevi_session::{Motion, PlayerId, Transform};

use crate::world::World;
use crate::world::blasts::lasting::Full;
use crate::world::blasts::{
    FIRE_LIFE, FIRE_OUT_REACH, MAX_LASTING_FIRES, MAX_LASTING_FIRES_PER_RESOURCE, RELIGHT_EVERY,
};
use crate::world::decisions::Decisions;
use crate::world::routing::Sky;
use crate::world::rules::tests::{moment, world};

/// A minute: longer than the server keeps a fire without a duration.
const MINUTE: Duration = Duration::from_secs(60);
/// Far from the fire: more than the games' range of it.
const AWAY: [f32; 3] = [1000.0, 0.0, 0.0];

/// Player 1 by the fire's place, player 2 far away.
fn street(now: Instant) -> World<()> {
    world(&[(1, [2.0, 0.0, 0.0]), (2, AWAY)], now)
}

fn walk(world: &mut World<()>, player: u64, at: [f32; 3]) {
    let player = world.players.get_mut(&PlayerId::new(player)).unwrap();
    player.motion = Some(Motion {
        sequence: 2,
        transform: Some(Transform::new(at, 0.0).unwrap()),
    });
}

fn start(world: &mut World<()>, resource: &str, now: Instant) -> Result<(u32, Decisions), Full> {
    start_at(world, resource, [0.0; 3], now)
}

fn start_at(
    world: &mut World<()>,
    resource: &str,
    at: [f32; 3],
    now: Instant,
) -> Result<(u32, Decisions), Full> {
    let (id, decisions) = world.start_lasting_fire(resource, (at, None), MINUTE, moment(now));
    Ok((id?, decisions))
}

/// The fires at a place `to` was ordered to light; a player who burns is another order.
fn fires_to(decisions: &Decisions, to: u64) -> usize {
    decisions
        .orders
        .iter()
        .filter(|(id, _)| id.get() == to)
        .filter(|(_, order)| matches!(order, Order::Fire(fire) if fire.player == 0))
        .count()
}

fn put_out_for(decisions: &Decisions, to: u64) -> Vec<([f32; 3], f32)> {
    decisions
        .orders
        .iter()
        .filter(|(id, _)| id.get() == to)
        .filter_map(|(_, order)| match order {
            Order::FireOut(out) => Some((out.at, out.radius)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_lasting_fire_is_kept_its_time_and_lit_for_a_game_that_comes_later() {
    let now = Instant::now();
    let mut world = street(now);
    let (id, decisions) = start(&mut world, "camp", now).unwrap();
    assert_eq!(id, 1);
    assert_eq!((fires_to(&decisions, 1), fires_to(&decisions, 2)), (1, 0));
    // Kept past the 20 seconds of a fire without a duration.
    let later = now + FIRE_LIFE + Duration::from_secs(1);
    assert_eq!(world.lasting_fires("camp", later).len(), 1);
    // Player 2 comes near: ordered once, again only after the relight time.
    walk(&mut world, 2, [10.0, 0.0, 0.0]);
    let near = world.exposure(PlayerId::new(2), moment(later));
    assert_eq!(fires_to(&near, 2), 1);
    let soon = world.exposure(PlayerId::new(2), moment(later + Duration::from_secs(1)));
    assert_eq!(fires_to(&soon, 2), 0);
    let again = world.exposure(PlayerId::new(2), moment(later + RELIGHT_EVERY));
    assert_eq!(fires_to(&again, 2), 1);
    // Its time is up: the games near put it out, and it is gone.
    let over = world.exposure(PlayerId::new(1), moment(now + MINUTE));
    assert_eq!(put_out_for(&over, 1), [([0.0; 3], FIRE_OUT_REACH)]);
    assert_eq!(put_out_for(&over, 2), [([0.0; 3], FIRE_OUT_REACH)]);
    assert!(world.lasting_fires("camp", now + MINUTE).is_empty());
    assert!(world.blasts.quiet());
}

#[test]
fn a_game_of_another_bucket_is_never_ordered_a_lasting_fire() {
    let now = Instant::now();
    let mut world = street(now);
    world
        .set_player_bucket(PlayerId::new(2), 4, (Sky::NOON, now))
        .unwrap();
    walk(&mut world, 2, [5.0, 0.0, 0.0]);
    let (_, decisions) = start(&mut world, "camp", now).unwrap();
    assert_eq!(fires_to(&decisions, 2), 0);
    let later = world.exposure(PlayerId::new(2), moment(now + RELIGHT_EVERY));
    assert_eq!(fires_to(&later, 2), 0);
}

#[test]
fn a_lasting_fire_is_stopped_only_by_its_resource_or_near_it() {
    let now = Instant::now();
    let mut world = street(now);
    let (id, _) = start(&mut world, "camp", now).unwrap();
    // Another resource's id is not this one's.
    let (stopped, decisions) = world.stop_lasting_fire("other", id);
    assert!(!stopped && decisions.orders.is_empty());
    let (stopped, decisions) = world.stop_lasting_fire("camp", id);
    assert!(stopped);
    assert_eq!(put_out_for(&decisions, 1), [([0.0; 3], FIRE_OUT_REACH)]);
    assert!(!world.stop_lasting_fire("camp", id).0, "once");
    // Near a place: every resource's there, counted, and whatever burns there put out.
    start(&mut world, "camp", now).unwrap();
    start(&mut world, "other", now).unwrap();
    let (count, decisions) = world.stop_fires_near([1.0, 0.0, 0.0], 5.0, 0);
    assert_eq!(count, 2);
    assert!(put_out_for(&decisions, 1).contains(&([1.0, 0.0, 0.0], 5.0)));
    assert_eq!(world.stop_fires_near([1.0, 0.0, 0.0], 5.0, 0).0, 0);
}

#[test]
fn a_resource_that_stops_puts_its_lasting_fires_out() {
    let now = Instant::now();
    let mut world = street(now);
    start(&mut world, "camp", now).unwrap();
    start_at(&mut world, "other", [50.0, 0.0, 0.0], now).unwrap();
    let decisions = world.resource_stopped("camp");
    assert_eq!(put_out_for(&decisions, 1).len(), 1);
    assert!(world.lasting_fires("camp", now).is_empty());
    assert_eq!(world.lasting_fires("other", now).len(), 1);
}

#[test]
fn the_server_and_each_resource_keep_only_so_many_lasting_fires() {
    let now = Instant::now();
    let mut world = street(now);
    for _ in 0..MAX_LASTING_FIRES_PER_RESOURCE {
        start(&mut world, "camp", now).unwrap();
    }
    assert_eq!(start(&mut world, "camp", now).err(), Some(Full::Resource));
    for _ in MAX_LASTING_FIRES_PER_RESOURCE..MAX_LASTING_FIRES {
        start(&mut world, "other", now).unwrap();
    }
    assert_eq!(start(&mut world, "third", now).err(), Some(Full::Server));
}

#[test]
fn a_lasting_fire_sets_alight_whoever_comes_into_it_while_it_lasts() {
    let now = Instant::now();
    let mut world = street(now);
    start(&mut world, "camp", now).unwrap();
    // Long after a fire without a duration would be forgotten, it still sets player 2 alight:
    // every game near is ordered to show them burning.
    let later = now + FIRE_LIFE + Duration::from_secs(5);
    walk(&mut world, 2, [0.5, 0.0, 0.0]);
    world.exposure(PlayerId::new(2), moment(later));
    assert!(!world.blasts.quiet());
    assert!(
        !world.blasts.ignite(PlayerId::new(2), None, 0, later),
        "burning already"
    );
}

#[test]
fn a_player_who_leaves_is_forgotten_by_the_lasting_fires() {
    let now = Instant::now();
    let mut world = street(now);
    let (id, _) = start(&mut world, "camp", now).unwrap();
    assert_eq!(world.blasts.lasting.told(id), [PlayerId::new(1)]);
    world.seats.remove(&PlayerId::new(1));
    walk(&mut world, 2, [5.0, 0.0, 0.0]);
    world.exposure(PlayerId::new(2), moment(now));
    assert_eq!(world.blasts.lasting.told(id), [PlayerId::new(2)]);
}

#[test]
fn a_game_that_comes_back_to_a_lasting_fire_is_shown_it_at_once() {
    let now = Instant::now();
    let mut world = street(now);
    start(&mut world, "camp", now).unwrap();
    walk(&mut world, 1, AWAY);
    world.exposure(PlayerId::new(1), moment(now + Duration::from_secs(1)));
    walk(&mut world, 1, [2.0, 0.0, 0.0]);
    let back = world.exposure(PlayerId::new(1), moment(now + Duration::from_secs(2)));
    assert_eq!(fires_to(&back, 1), 1);
}

#[test]
fn a_fire_that_ends_leaves_its_neighbour_burning() {
    let now = Instant::now();
    let mut world = street(now);
    let (id, _) = start(&mut world, "camp", now).unwrap();
    let beside = [4.0, 0.0, 0.0];
    start_at(&mut world, "other", beside, now).unwrap();
    let (_, decisions) = world.stop_lasting_fire("camp", id);
    assert_eq!(put_out_for(&decisions, 1), [([0.0; 3], 2.0)]);
    // A game may have lit one fire for both: it is told of the other again.
    let next = world.exposure(PlayerId::new(1), moment(now));
    assert_eq!(fires_to(&next, 1), 1);
    // At one place nothing is put out while the other goes on.
    let (twin, _) = start_at(&mut world, "camp", beside, now).unwrap();
    let (stopped, decisions) = world.stop_lasting_fire("camp", twin);
    assert!(stopped && put_out_for(&decisions, 1).is_empty());
}

#[test]
fn a_fire_put_out_sets_nobody_alight_whoever_lit_it() {
    let now = Instant::now();
    let mut world = street(now);
    let fire = |world: &mut World<()>| world.blasts.add_fire_in([0.0; 3], 0, None, 0, now);
    let burns = |world: &mut World<()>| {
        walk(world, 2, [0.5, 0.0, 0.0]);
        world.exposure(PlayerId::new(2), moment(now));
        !world.blasts.ignite(PlayerId::new(2), None, 0, now)
    };
    fire(&mut world);
    world.stop_fires_near([0.0; 3], 5.0, 1);
    assert!(burns(&mut world), "another bucket's are left");
    let mut world = street(now);
    fire(&mut world);
    world.stop_fires_near([0.0; 3], 5.0, 0);
    assert!(!burns(&mut world));
}

#[test]
fn a_fire_whose_time_is_up_takes_no_place_while_nobody_plays() {
    let now = Instant::now();
    let mut world = world(&[], now);
    for _ in 0..MAX_LASTING_FIRES_PER_RESOURCE {
        start(&mut world, "camp", now).unwrap();
    }
    let later = now + MINUTE;
    assert!(world.lasting_fires("camp", later).is_empty());
    assert!(start(&mut world, "camp", later).is_ok());
}
