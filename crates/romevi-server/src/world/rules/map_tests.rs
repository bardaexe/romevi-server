// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The map's broken and looted objects: a game's report held and told, the games told as they
//! come near, a resource's word, the reset timer, the limits and the buckets.
use std::time::{Duration, Instant};

use romevi_session::map_object::{MapObject, map_object_state};
use romevi_session::order::Order;
use romevi_session::{Error, Motion, Player, PlayerId, Transform};

use crate::world::decisions::Decisions;
use crate::world::objects::map::{
    FORGET_RADIUS, MAP_OBJECT_CHANGED, MAX_HELD, NEAR_EVERY, REPORTS_BURST, TELL_RADIUS,
};
use crate::world::roster::{Requester, Seat};
use crate::world::routing::Sky;
use crate::world::{Moment, World};

const CASE: u64 = 0xF00D_0000_0000_BEEF;
const SHOP: [f32; 3] = [100.0, 200.0, 30.0];

fn world(players: &[(u64, [f32; 3])], now: Instant) -> World<()> {
    let mut world = World::new();
    for (id, at) in players {
        let id = PlayerId::new(*id);
        world.players.insert(
            id,
            Player {
                id,
                name: format!("player {}", id.get()),
                motion: Some(Motion {
                    sequence: 1,
                    transform: Some(Transform::new(*at, 0.0).unwrap()),
                }),
            },
        );
        let mut seat = Seat::new((), id.get() + 100, now);
        seat.loaded = Some(world.world_epoch);
        world.seats.insert(id, seat);
    }
    world
}

fn member(id: u64) -> Requester {
    Requester {
        id: PlayerId::new(id),
        connection: id + 100,
    }
}

fn moment(now: Instant) -> Moment {
    Moment {
        now,
        clock: 10_000,
        requires_spawn: false,
    }
}

fn case(state: u8) -> MapObject {
    MapObject {
        model: CASE,
        position: SHOP,
        state,
    }
}

fn away(metres: f32) -> [f32; 3] {
    [SHOP[0] + metres, SHOP[1], SHOP[2]]
}

/// The map objects ordered to `to`.
fn told(decisions: &Decisions, to: u64) -> Vec<MapObject> {
    decisions
        .orders
        .iter()
        .filter(|(id, _)| id.get() == to)
        .filter_map(|(_, order)| match order {
            Order::MapObjects(objects) => Some(objects.objects.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

fn move_to(world: &mut World<()>, id: u64, at: [f32; 3]) {
    let player = world.players.get_mut(&PlayerId::new(id)).unwrap();
    player.motion = Some(Motion {
        sequence: 2,
        transform: Some(Transform::new(at, 0.0).unwrap()),
    });
}

#[test]
fn a_report_is_held_told_to_the_others_in_reach_and_answered_to_its_sender() {
    let now = Instant::now();
    let mut world = world(&[(1, away(5.0)), (2, away(100.0)), (3, away(400.0))], now);
    let broken = case(map_object_state::BROKEN);
    let decisions = world
        .map_object_reported(&member(1), broken, moment(now))
        .unwrap();
    assert_eq!(told(&decisions, 1), [broken], "the sender is answered");
    assert_eq!(told(&decisions, 2), [broken]);
    assert!(told(&decisions, 3).is_empty());
    assert_eq!(decisions.resources.len(), 1);
    let (source, event) = &decisions.resources[0];
    assert_eq!((*source, event.name.as_str()), (1, MAP_OBJECT_CHANGED));
    assert_eq!(event.args[0]["broken"], true);
    assert_eq!(event.args[0]["looted"], false);
    assert_eq!(event.args[0]["bucket"], 0);
    assert_eq!(world.map_objects_within(0, SHOP, 10.0), [broken]);
    // The same report again changes nothing: only its sender is answered; a looting adds its
    // bit.
    let again = world
        .map_object_reported(&member(1), broken, moment(now))
        .unwrap();
    assert_eq!(told(&again, 1), [broken]);
    assert!(told(&again, 2).is_empty() && again.resources.is_empty());
    let looted = MapObject {
        position: [SHOP[0] + 0.05, SHOP[1], SHOP[2]],
        ..case(map_object_state::LOOTED)
    };
    let decisions = world
        .map_object_reported(&member(1), looted, moment(now))
        .unwrap();
    assert_eq!(told(&decisions, 2), [case(map_object_state::KNOWN)]);
}

#[test]
fn a_report_out_of_reach_off_shape_or_past_the_allowance_is_dropped() {
    let now = Instant::now();
    let mut world = world(&[(1, away(80.0)), (2, away(5.0))], now);
    let broken = case(map_object_state::BROKEN);
    let far = world
        .map_object_reported(&member(1), broken, moment(now))
        .unwrap();
    assert!(far.orders.is_empty() && far.resources.is_empty());
    assert!(world.map_objects_within(0, SHOP, 10.0).is_empty());
    for wrong in [case(0), case(8), MapObject { model: 0, ..broken }] {
        assert!(matches!(
            world.map_object_reported(&member(2), wrong, moment(now)),
            Err(Error::BadFrame)
        ));
    }
    // A player not in the world is not heard.
    world.seats.get_mut(&PlayerId::new(1)).unwrap().loaded = None;
    move_to(&mut world, 1, away(1.0));
    assert!(
        world
            .map_object_reported(&member(1), broken, moment(now))
            .unwrap()
            .resources
            .is_empty()
    );
    // A burst, then nothing until the allowance refills.
    let mut taken = 0;
    for step in 0..(REPORTS_BURST as u32 + 10) {
        let object = MapObject {
            position: away(step as f32),
            ..broken
        };
        let decisions = world
            .map_object_reported(&member(2), object, moment(now))
            .unwrap();
        taken += decisions.resources.len();
    }
    assert_eq!(taken, REPORTS_BURST as usize);
    let later = now + Duration::from_secs(1);
    let decisions = world
        .map_object_reported(
            &member(2),
            MapObject {
                position: away(-3.0),
                ..broken
            },
            moment(later),
        )
        .unwrap();
    assert_eq!(decisions.resources.len(), 1);
}

#[test]
fn a_player_who_comes_near_is_told_once_and_again_after_going_far() {
    let now = Instant::now();
    let mut world = world(&[(1, away(1.0)), (2, away(1000.0))], now);
    world
        .map_object_reported(&member(1), case(map_object_state::BROKEN), moment(now))
        .unwrap();
    let mut at = now;
    let mut step = |world: &mut World<()>| {
        at += NEAR_EVERY;
        world.maintain_map_objects(None, moment(at))
    };
    assert!(told(&step(&mut world), 2).is_empty());
    move_to(&mut world, 2, away(TELL_RADIUS - 1.0));
    let near = step(&mut world);
    assert_eq!(told(&near, 2), [case(map_object_state::BROKEN)]);
    // The sender was marked told when it reported.
    assert!(told(&near, 1).is_empty());
    assert!(told(&step(&mut world), 2).is_empty());
    move_to(&mut world, 2, away(FORGET_RADIUS + 1.0));
    step(&mut world);
    move_to(&mut world, 2, away(10.0));
    assert_eq!(told(&step(&mut world), 2).len(), 1);
    // Not more often than once a NEAR_EVERY.
    let soon = world.maintain_map_objects(None, moment(at));
    assert!(soon.orders.is_empty());
}

#[test]
fn a_reset_tells_state_zero_to_those_told_and_removes_the_entry() {
    let now = Instant::now();
    let mut world = world(&[(1, away(1.0)), (2, away(20.0)), (3, away(2000.0))], now);
    world
        .map_object_reported(&member(1), case(map_object_state::BROKEN), moment(now))
        .unwrap();
    let (count, decisions) = world.reset_map_objects(0, Some((SHOP, 30.0)));
    assert_eq!(count, 1);
    assert_eq!(told(&decisions, 1), [case(0)]);
    assert_eq!(told(&decisions, 2), [case(0)]);
    assert!(told(&decisions, 3).is_empty());
    assert_eq!(decisions.resources[0].0, 0);
    assert!(world.map_objects_within(0, SHOP, 10.0).is_empty());
    assert_eq!(world.reset_map_objects(0, None).0, 0);
}

#[test]
fn a_resource_s_word_sets_the_state_and_both_false_puts_it_back() {
    let now = Instant::now();
    let mut world = world(&[(1, away(10.0))], now);
    let decisions = world.set_map_object(0, case(map_object_state::LOOTED), now);
    assert_eq!(told(&decisions, 1), [case(map_object_state::LOOTED)]);
    assert_eq!(decisions.resources[0].0, 0);
    // The resource's word is the state, not added to it.
    let decisions = world.set_map_object(0, case(map_object_state::BROKEN), now);
    assert_eq!(told(&decisions, 1), [case(map_object_state::BROKEN)]);
    let decisions = world.set_map_object(0, case(0), now);
    assert_eq!(told(&decisions, 1), [case(0)]);
    assert!(world.map_objects_within(0, SHOP, 10.0).is_empty());
    assert!(world.set_map_object(0, case(0), now).resources.is_empty());
}

#[test]
fn held_objects_expire_by_the_time_given() {
    let now = Instant::now();
    let mut world = world(&[(1, away(1.0))], now);
    world.set_map_object(0, case(map_object_state::BROKEN), now);
    let reset = Some(Duration::from_secs(60));
    let early = world.maintain_map_objects(reset, moment(now + Duration::from_secs(30)));
    assert!(early.resources.is_empty());
    let late = world.maintain_map_objects(reset, moment(now + Duration::from_secs(61)));
    assert_eq!(told(&late, 1), [case(0)]);
    assert!(world.map_objects_within(0, SHOP, 10.0).is_empty());
    // Without a time nothing expires.
    world.set_map_object(0, case(map_object_state::BROKEN), now);
    let never = world.maintain_map_objects(None, moment(now + Duration::from_secs(100_000)));
    assert!(never.resources.is_empty());
}

#[test]
fn a_full_bucket_puts_its_oldest_back() {
    let now = Instant::now();
    let mut world = world(&[], now);
    for i in 0..MAX_HELD {
        let object = MapObject {
            position: [i as f32, 0.0, 0.0],
            ..case(map_object_state::BROKEN)
        };
        world.set_map_object(0, object, now + Duration::from_millis(i as u64));
    }
    let newest = MapObject {
        position: [-5.0, 0.0, 0.0],
        ..case(map_object_state::BROKEN)
    };
    let decisions = world.set_map_object(0, newest, now + Duration::from_secs(3600));
    assert_eq!(decisions.resources.len(), 2);
    assert_eq!(world.map_objects.held.len(), MAX_HELD);
    assert!(world.map_objects_within(0, [0.0; 3], 0.5).is_empty());
    // Another bucket has room of its own.
    world.set_map_object(1, newest, now);
    assert_eq!(world.map_objects.held.len(), MAX_HELD + 1);
}

#[test]
fn buckets_are_apart() {
    let now = Instant::now();
    let mut world = world(&[(1, away(1.0)), (2, away(10.0))], now);
    world.set_player_bucket(PlayerId::new(2), 5, (Sky::NOON, now));
    let decisions = world
        .map_object_reported(&member(1), case(map_object_state::BROKEN), moment(now))
        .unwrap();
    assert!(told(&decisions, 2).is_empty());
    assert!(world.map_objects_within(5, SHOP, 10.0).is_empty());
    assert_eq!(world.map_objects_within(0, SHOP, 10.0).len(), 1);
    let decisions = world.set_map_object(5, case(map_object_state::LOOTED), now);
    assert_eq!(told(&decisions, 2), [case(map_object_state::LOOTED)]);
    assert!(told(&decisions, 1).is_empty());
    assert_eq!(decisions.resources[0].1.args[0]["bucket"], 5);
    // A player who leaves is forgotten whole.
    world.players.remove(&PlayerId::new(2));
    world.maintain_map_objects(None, moment(now));
    assert!(!world.map_objects.told.contains_key(&PlayerId::new(2)));
}
