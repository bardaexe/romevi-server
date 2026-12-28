// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Spectators in the world's rules: what their game is ordered, where their view is made from,
//! and that no rule picks their game for a place.
use std::time::Instant;

use romevi_session::entity::{Body, EntityId};
use romevi_session::order::{Order, Spectate};
use romevi_session::state::Sync;
use romevi_session::{DRIVER, Motion, Player, PlayerId, Transform};

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::{Lifetimes, Refusal};
use crate::world::roster::Seat;
use crate::world::rules::peds::ResourceLimits;
use crate::world::spectators::{Feed, Refused};

/// A model no game would make, for the tests' entities.
const MODEL: u64 = 0x0123_4567_89AB_CDEF;
const LIMITS: ResourceLimits = ResourceLimits {
    entities: 100,
    peds: 10,
};
/// Far from everyone in the tests: where a feed is put.
const FAR: [f32; 3] = [2000.0, 0.0, 10.0];

fn id(number: u64) -> PlayerId {
    PlayerId::new(number)
}

/// A world of the given players at their places, each in it and heard from at `now`.
fn world(players: &[(u64, [f32; 3])], now: Instant) -> World<()> {
    let mut world = World::new();
    for (number, at) in players {
        let player = id(*number);
        world.players.insert(
            player,
            Player {
                id: player,
                name: format!("player {number}"),
                motion: Some(Motion {
                    sequence: 1,
                    transform: Some(Transform::new(*at, 0.0).unwrap()),
                }),
            },
        );
        let mut seat = Seat::new((), number + 100, now);
        seat.loaded = Some(world.world_epoch);
        seat.heard = Some(now);
        world.seats.insert(player, seat);
        world.file_player(player);
    }
    world
}

/// The spectate orders `to` got.
fn told(decisions: &Decisions, to: u64) -> Vec<Spectate> {
    decisions
        .orders
        .iter()
        .filter(|(player, _)| player.get() == to)
        .filter_map(|(_, order)| match order {
            Order::Spectate(told) => Some(told.clone()),
            _ => None,
        })
        .collect()
}

fn point() -> Feed {
    Feed::Point {
        at: FAR,
        look: Some([2010.0, 0.0, 10.0]),
    }
}

#[test]
fn a_spectator_s_view_follows_the_feed_and_nobody_is_shown_their_body() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [5.0, 0.0, 0.0])], now);
    let decisions = world.spectate(id(1), "arena", point(), false).unwrap();
    let order = &told(&decisions, 1)[0];
    assert!(order.on && order.at == FAR && order.look == Some([2010.0, 0.0, 10.0]));
    assert!(world.spectating(id(1)));
    assert_eq!(world.viewpoint(id(1)).unwrap().position(), FAR);
    // Their body stays where it was, and is theirs.
    assert_eq!(world.pose(id(1)).unwrap().position(), [0.0; 3]);
    // Their game asks for nothing near a place, and no rule places them.
    assert_eq!(world.member_at(id(1), 101, false), Err(Refusal::Absent));
    assert_eq!(
        world.member_at(id(2), 102, false),
        Ok(Some([5.0, 0.0, 0.0]))
    );
    let placed = world.presences(now, false);
    assert_eq!(placed[0].position, None);
    assert_eq!(placed[1].position, Some([5.0, 0.0, 0.0]));
    let sync = Sync {
        epoch: world.world_epoch,
        sequence: 2,
        ack: 0,
        base: 0,
        sample: None,
        reports: Vec::new(),
    };
    let moment = crate::world::Moment {
        now,
        clock: 10_000,
        requires_spawn: false,
    };
    let theirs = world
        .take_sync(id(1), &sync, moment, Default::default(), Lifetimes::default)
        .unwrap();
    assert_eq!(theirs.view.at.unwrap().position(), FAR);
    let others = world
        .take_sync(id(2), &sync, moment, Default::default(), Lifetimes::default)
        .unwrap();
    assert!(
        others.view.others.is_empty(),
        "the parked body is not shown"
    );
    world.players.get_mut(&id(1)).unwrap().motion = Some(Motion {
        sequence: 3,
        transform: Some(Transform::new([0.0; 3], 0.0).unwrap()),
    });
    // Let go, they are shown and placed again.
    let decisions = world.stop_spectating(id(1), "arena").unwrap();
    assert_eq!(told(&decisions, 1), [Spectate::default()]);
    assert_eq!(world.viewpoint(id(1)).unwrap().position(), [0.0; 3]);
    assert_eq!(world.presences(now, false)[0].position, Some([0.0; 3]));
}

#[test]
fn a_shared_entity_near_a_spectator_s_body_goes_to_another_game() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [40.0, 0.0, 0.0])], now);
    let (ped, _) = world
        .create_ped("gang", MODEL, ([1.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    world.maintain_entities(now, false, Lifetimes::default);
    assert_eq!(world.entities.get(ped).unwrap().simulator, Some(id(1)));
    world.spectate(id(1), "arena", point(), false).unwrap();
    let later = now + crate::world::entities::MAINTAIN_EVERY;
    for seat in world.seats.values_mut() {
        seat.heard = Some(later);
    }
    world.maintain_entities(later, false, Lifetimes::default);
    assert_eq!(world.entities.get(ped).unwrap().simulator, Some(id(2)));
}

#[test]
fn a_followed_player_is_tracked_and_kept_where_last_seen_once_gone() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [30.0, 0.0, 0.0]), (3, [9.0; 3])], now);
    let decisions = world.spectate(id(1), "arena", Feed::Player(id(2)), false);
    let order = &told(&decisions.unwrap(), 1)[0];
    assert_eq!((order.player, order.at), (2, [30.0, 0.0, 0.0]));
    world.players.get_mut(&id(2)).unwrap().motion = Some(Motion {
        sequence: 2,
        transform: Some(Transform::new([60.0, 0.0, 0.0], 0.0).unwrap()),
    });
    assert_eq!(world.feed_at(id(1)), Some([60.0, 0.0, 0.0]));
    world.keep_feed(id(1));
    world.remove(id(2));
    assert_eq!(world.feed_at(id(1)), Some([60.0, 0.0, 0.0]));
    // Nobody follows themselves, a spectator, someone gone or in another bucket.
    let follow = |world: &mut World<()>, who: u64, whom: u64| {
        world
            .spectate(id(who), "arena", Feed::Player(id(whom)), false)
            .err()
    };
    assert_eq!(follow(&mut world, 3, 3), Some(Refused::Unwatchable));
    assert_eq!(follow(&mut world, 3, 1), Some(Refused::Unwatchable));
    assert_eq!(follow(&mut world, 3, 2), Some(Refused::Gone));
    let sky = crate::world::routing::Sky::NOON;
    world.entities.routing.put(id(3), 7, sky, now);
    world.players.insert(
        id(4),
        Player {
            id: id(4),
            name: "player 4".into(),
            motion: None,
        },
    );
    assert_eq!(follow(&mut world, 3, 4), Some(Refused::Bucket));
    // One not in the world is no spectator.
    world.seats.get_mut(&id(3)).unwrap().loaded = None;
    assert_eq!(
        world.spectate(id(3), "arena", point(), false).err(),
        Some(Refused::NotSpawned)
    );
}

#[test]
fn one_resource_holds_a_spectator_and_lets_go_when_it_stops() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let (car, _) = world
        .create_vehicle("garage", MODEL, &Body::at([1.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    world
        .entities
        .sit(id(1), car, DRIVER, None, true, now)
        .unwrap();
    let decisions = world.spectate(id(1), "arena", point(), false).unwrap();
    // Out of the car first, then the camera.
    let names: Vec<&str> = decisions.orders.iter().map(|(_, o)| o.name()).collect();
    assert_eq!(names, ["seatOrder", "spectate"]);
    assert_eq!(world.entities.seat_of(id(1)), None);
    assert_eq!(
        world.spectate(id(1), "other", point(), false).err(),
        Some(Refused::NotYours)
    );
    let entity = Feed::Entity(EntityId::new(u64::from(car.get())).unwrap());
    let moved = world.spectate(id(1), "arena", entity, false).unwrap();
    assert_eq!(told(&moved, 1)[0].entity, car.get());
    assert!(world.stop_spectating(id(1), "other").is_err());
    let stopped = world.resource_stopped("arena");
    assert_eq!(told(&stopped, 1), [Spectate::default()]);
    assert!(!world.spectating(id(1)));
}

#[test]
fn a_spectator_following_a_player_sees_what_that_player_sees() {
    use crate::world::sight::{Occluder, Settings};
    use crate::world::views::Viewer;
    let now = Instant::now();
    let moment = crate::world::Moment {
        now,
        clock: 10_000,
        requires_spawn: false,
    };
    // 1 watches 2; 3 stands behind a wall from 2, in the open from 1's parked body.
    let mut world = world(
        &[
            (1, [100.0, 40.0, 0.0]),
            (2, [100.0, 0.0, 0.0]),
            (3, [140.0, 0.0, 0.0]),
        ],
        now,
    );
    world
        .name_occluder(
            "wall",
            Occluder {
                center: [120.0, 0.0, 0.0],
                size: [0.5, 30.0, 40.0],
                heading: 0.0,
                bucket: None,
            },
        )
        .unwrap();
    world
        .spectate(id(1), "arena", Feed::Player(id(2)), false)
        .unwrap();
    let settings = Settings::default();
    let listed = |world: &World<()>, viewer: &mut Viewer| {
        let mut parts = world.view_parts(id(1), true, moment);
        parts.view(viewer, &settings, 0);
        viewer.listed().0
    };
    let mut viewer = Viewer::default();
    let shown = listed(&world, &mut viewer);
    assert!(
        shown.contains(&id(2)),
        "the followed player is always shown"
    );
    assert!(!shown.contains(&id(3)), "hidden from the followed player");
    // Turn by turn the same players as the followed player's own view, and the player.
    let mut theirs = Viewer::default();
    let mut parts = world.view_parts(id(2), true, moment);
    parts.view(&mut theirs, &settings, 0);
    let mut others = shown.clone();
    others.retain(|other| *other != id(2));
    assert_eq!(others, theirs.listed().0);
    // What the followed player sees through, a mark of theirs, the spectator sees too.
    world.set_sees_all(id(2), "arena", true);
    assert!(listed(&world, &mut Viewer::default()).contains(&id(3)));
}

/// A rocket's explosion claimed by `claimer`'s game at `at`, judged by the world now.
fn claim_explosion(world: &mut World<()>, claimer: u64, at: [f32; 3], now: Instant) -> Decisions {
    use romevi_session::blast::Explosion;
    use romevi_session::packet::ToServer;
    /// The game's number for a rocket's explosion.
    const ROCKET: u32 = 38;
    let member = crate::world::roster::Requester {
        id: id(claimer),
        connection: claimer + 100,
    };
    let claim = ToServer::Explosion(Explosion {
        seen: 0,
        kind: ROCKET,
        at,
        scale: 1.0,
        own: true,
        weapon: 0,
        projectile: None,
        vehicle: None,
    });
    let timing = super::blasts::Timing {
        moment: crate::world::Moment {
            now,
            clock: 0,
            requires_spawn: false,
        },
        window: 0,
        sight: crate::world::sight::Settings::default(),
        claims: Default::default(),
    };
    world.blast_claim(&member, &claim, timing).unwrap().unwrap()
}

#[test]
fn a_spectator_neither_sets_off_explosions_nor_is_hurt_by_them() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [4.0, 0.0, 0.0])], now);
    world.spectate(id(2), "arena", point(), false).unwrap();
    // The spectator's game claims one where its parked body is: refused, nobody hurt.
    let refused = claim_explosion(&mut world, 2, [4.0, 0.0, 0.0], now);
    assert!(refused.harms.is_empty());
    assert!(
        refused
            .orders
            .iter()
            .all(|(_, order)| matches!(order, Order::BlastRefused(_)))
    );
    // Another's explosion beside the parked body hurts the one who is in the world only.
    let boom = claim_explosion(&mut world, 1, [3.0, 0.0, 0.0], now);
    let victims: Vec<PlayerId> = boom.harms.iter().map(|harm| harm.victim).collect();
    assert!(!victims.contains(&id(2)), "{victims:?}");
    // Let go, they are in the explosions again.
    world.stop_spectating(id(2), "arena").unwrap();
    let boom = claim_explosion(&mut world, 1, [3.0, 0.0, 0.0], now);
    assert!(boom.harms.iter().any(|harm| harm.victim == id(2)));
}

#[test]
fn one_held_above_is_out_of_the_world_and_sees_it_from_where_the_camera_looks() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [4.0, 0.0, 0.0])], now);
    let decisions = world.held_above(id(1), true, Some(FAR));
    assert!(decisions.orders.is_empty(), "their game was told already");
    assert!(world.spectating(id(1)) && !world.watches(id(1)));
    assert_eq!(world.viewpoint(id(1)).unwrap().position(), FAR);
    let refused = world.spectate(id(1), "arena", point(), false).err();
    assert_eq!(refused, Some(Refused::Above));
    // On the way down: from their own place.
    world.held_above(id(1), true, None);
    assert_eq!(world.viewpoint(id(1)).unwrap().position(), [0.0; 3]);
    world.held_above(id(1), false, None);
    assert!(!world.spectating(id(1)));
    world.spectate(id(1), "arena", point(), false).unwrap();
}
