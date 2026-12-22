// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The world's rules alone: no server, no sockets, a fixed moment. Each test calls a
//! [`World`] method and checks what it decided.
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use romevi_script::Blast;
use romevi_session::entity::{Body, EntityId, Kind};
use romevi_session::packet::Ambient;
use romevi_session::resource::Event;
use romevi_session::state::Sync;
use romevi_session::{Error, Motion, Player, PlayerId, Transform};

use crate::world::decisions::Decisions;
use crate::world::entities::limits::Limits;
use crate::world::entities::{Happening, Lifetimes, Origin, Refusal, Removal};
use crate::world::roster::{GRACE, Requester, Seat};
use crate::world::routing::Sky;
use crate::world::rules::blasts::Timing;
use crate::world::rules::peds::ResourceLimits;
use crate::world::rules::told;
use crate::world::streets::Asked;
use crate::world::vehicles::Pending;
use crate::world::{Moment, World};

/// A model no game would make, for the tests' entities.
pub(super) const MODEL: u64 = 0x0123_4567_89AB_CDEF;
/// What resources may make, as the owner sets it by default.
pub(super) const LIMITS: ResourceLimits = ResourceLimits {
    entities: 100,
    peds: 10,
};

/// A world of the given players, each at their place, connected on connection `id + 100`,
/// with the current world loaded.
pub(super) fn world(players: &[(u64, [f32; 3])], now: Instant) -> World<()> {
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
        let mut seat = Seat::new((), connection(id), now);
        seat.loaded = Some(world.world_epoch);
        world.seats.insert(id, seat);
    }
    world
}

fn connection(id: PlayerId) -> u64 {
    id.get() + 100
}

pub(super) fn member(id: u64) -> Requester {
    let id = PlayerId::new(id);
    Requester {
        id,
        connection: connection(id),
    }
}

pub(super) fn moment(now: Instant) -> Moment {
    Moment {
        now,
        clock: 10_000,
        requires_spawn: false,
    }
}

pub(super) fn names(events: &[(u64, Event)]) -> Vec<&str> {
    events
        .iter()
        .map(|(_, event)| event.name.as_str())
        .collect()
}

/// The orders `to` got, by name.
fn orders_to(decisions: &Decisions, to: u64) -> Vec<&str> {
    decisions
        .orders
        .iter()
        .filter(|(id, _)| id.get() == to)
        .map(|(_, order)| order.name())
        .collect()
}

#[test]
fn fights_a_resource_s_health_of_zero_kills_and_is_ordered_and_told() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let decisions = world.set_player_health(PlayerId::new(1), 0.0, now).unwrap();
    assert_eq!(orders_to(&decisions, 1), ["damage"]);
    assert_eq!(names(&decisions.resources), ["romevi:playerDied"]);
    assert!(world.seats[&PlayerId::new(1)].standing.dead());
    // Dead, they are not set again; nobody else is here.
    assert!(
        world
            .set_player_health(PlayerId::new(1), 50.0, now)
            .is_err()
    );
    assert!(
        world
            .set_player_health(PlayerId::new(2), 50.0, now)
            .is_err()
    );
}

#[test]
fn fights_a_shot_is_the_seat_holder_s_and_without_a_hit_decides_nothing() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let claim = || crate::world::fights::Claim {
        seen: 0,
        weapon: 0,
        origin: [0.0; 3],
        direction: [1.0, 0.0, 0.0],
        hit: None,
        shooter: None,
    };
    let stranger = Requester {
        id: PlayerId::new(1),
        connection: 7,
    };
    assert!(matches!(
        world.shot(&stranger, claim(), moment(now), 200),
        Err(Error::Key)
    ));
    let decisions = world.shot(&member(1), claim(), moment(now), 200).unwrap();
    assert!(decisions.orders.is_empty() && decisions.resources.is_empty());
}

#[test]
fn blasts_a_resource_s_explosion_is_shown_near_it_and_told() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [5000.0, 0.0, 0.0])], now);
    let timing = Timing {
        moment: moment(now),
        window: 200,
    };
    let blast = Blast::Explode {
        at: [1.0, 0.0, 0.0],
        kind: 0,
        scale: 1.0,
        owner: None,
    };
    let decisions = world.blast_order("arena", blast, timing);
    assert!(orders_to(&decisions, 1).contains(&"explosion"));
    assert!(orders_to(&decisions, 2).is_empty());
    assert!(names(&decisions.resources).contains(&"romevi:explosion"));
}

#[test]
fn vehicles_a_proposal_from_outside_the_world_is_refused_and_one_inside_brings_a_car() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let propose = |player: u64| Pending::Propose {
        player: PlayerId::new(player),
        connection: connection(PlayerId::new(player)),
        reference: 9,
        model: MODEL,
        body: Body::at([2.0, 0.0, 0.0], 0.0),
        seat: romevi_session::DRIVER,
    };
    let (asked, refused) = world.ask(propose(2), moment(now));
    assert!(asked.is_none());
    assert_eq!(orders_to(&refused, 2), ["proposal"]);
    let (asked, decisions) = world.ask(propose(1), moment(now));
    assert!(decisions.orders.is_empty());
    let decisions = world.settle(asked.unwrap(), false, moment(now));
    assert_eq!(orders_to(&decisions, 1), ["proposal"]);
    assert!(names(&decisions.resources).contains(&"romevi:entityCreated"));
    assert_eq!(world.entities_of(Kind::Vehicle).len(), 1);
}

#[test]
fn vehicles_only_the_driver_s_game_tunes_the_radio_and_only_to_a_station_of_the_game_s() {
    use romevi_session::{DRIVER, radio};
    const SOME_STATION: u32 = 0x1234_5678;
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0])], now);
    let car = world
        .entities
        .create(
            Kind::Vehicle,
            MODEL,
            &Body::at([0.0; 3], 0.0),
            Origin::Resource("test".into()),
        )
        .unwrap();
    world
        .entities
        .sit(PlayerId::new(1), car, DRIVER, None, true, now)
        .unwrap();
    world
        .entities
        .sit(PlayerId::new(2), car, 0, None, true, now)
        .unwrap();
    assert_eq!(world.radio_of(car), Some(radio::UNKNOWN));
    // A passenger's game, another seat's connection, or a car of no one: not taken.
    let tune = |world: &mut World<()>, player: u64, station: u32| {
        world.tuned_radio(&member(player), (car.get(), station))
    };
    assert!(tune(&mut world, 2, SOME_STATION).is_ok());
    let stranger = Requester {
        id: PlayerId::new(1),
        connection: 7,
    };
    assert!(matches!(
        world.tuned_radio(&stranger, (car.get(), SOME_STATION)),
        Err(Error::Key)
    ));
    assert!(tune(&mut world, 1, SOME_STATION).is_ok());
    assert_eq!(world.radio_of(car), Some(SOME_STATION));
    // The server's station and "nothing known" are not the game's to say.
    for station in [radio::SERVER, radio::UNKNOWN] {
        tune(&mut world, 1, station).unwrap();
        assert_eq!(world.radio_of(car), Some(SOME_STATION));
    }
    tune(&mut world, 1, radio::OFF).unwrap();
    assert_eq!(world.radio_of(car), Some(radio::OFF));
    // A resource may say anything, and leave it to the games again.
    world.set_radio(car, radio::SERVER).unwrap();
    assert_eq!(
        world.entities.get(car).unwrap().packed().detail.radio(),
        radio::SERVER
    );
    world.set_radio(car, radio::UNKNOWN).unwrap();
    assert_eq!(world.radio_of(car), Some(radio::UNKNOWN));
    assert_eq!(
        world.set_radio(EntityId::new(u64::from(car.get()) + 1).unwrap(), radio::OFF),
        Err(Refusal::Unknown)
    );
}

#[test]
fn peds_made_within_the_resource_s_limits_and_groups_go_to_every_game() {
    let now = Instant::now();
    let mut world = world(&[], now);
    let (_, decisions) = world
        .create_ped("gang", MODEL, ([0.0; 3], 0.0), LIMITS)
        .unwrap();
    assert_eq!(names(&decisions.resources), ["romevi:entityCreated"]);
    let none = ResourceLimits {
        entities: 100,
        peds: 1,
    };
    assert!(matches!(
        world.create_ped("gang", MODEL, ([0.0; 3], 0.0), none),
        Err(Refusal::Limit)
    ));
    let (_, decisions) = world.add_group("ballas").unwrap();
    assert_eq!(decisions.everyone.len(), 1);
    // The same group again changes nothing.
    let (_, decisions) = world.add_group("ballas").unwrap();
    assert!(decisions.everyone.is_empty());
}

#[test]
fn objects_a_door_is_its_resource_s_and_removed_once() {
    let now = Instant::now();
    let mut world = world(&[], now);
    let door = (77, MODEL, [0.0; 3]);
    let (id, _) = world.add_door("doors", door, LIMITS).unwrap();
    assert!(matches!(
        world.add_door("other", door, LIMITS),
        Err(Refusal::Taken)
    ));
    assert_eq!(world.door_locked(77), Some(false));
    world.lock_door(77, true).unwrap();
    assert_eq!(world.door_locked(77), Some(true));
    let removed = world.remove_door(77).unwrap();
    assert!(names(&removed.resources).contains(&"romevi:entityRemoved"));
    assert!(world.remove_door(77).is_none());
    assert!(world.entities.get(id).is_none());
}

#[test]
fn streets_a_model_kept_out_is_refused_as_the_resources_refusal() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    world.set_street_model_allowed("traffic", Some(MODEL), false);
    let asked = Asked {
        player: PlayerId::new(1),
        connection: connection(PlayerId::new(1)),
        proposals: vec![Ambient {
            reference: 4,
            kind: Kind::Ped.code(),
            model: MODEL,
            position: [3.0, 0.0, 0.0],
            rotation: [0.0; 3],
            velocity: [0.0; 3],
            engine: 200.0,
            body: 0.0,
            flags: 0,
            seat: None,
            appearance: Default::default(),
        }],
    };
    assert!(world.street_events(&asked).is_empty());
    let decisions = world.settle_street(asked, &BTreeSet::new(), Limits::default(), moment(now));
    assert_eq!(orders_to(&decisions, 1), ["streetAnswer"]);
    let romevi_session::Order::StreetAnswer(answer) = &decisions.orders[0].1 else {
        panic!("the streets' answer");
    };
    assert_eq!(answer.refused[0], (4, Refusal::Resource as u32));
    // Let back, it is no longer refused by model.
    world.set_street_model_allowed("traffic", None, true);
    assert!(!world.street_model_refused(MODEL));
}

#[test]
fn buckets_a_player_moved_is_sent_their_world_and_a_closed_bucket_is_told() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let sky = (Sky::NOON, now);
    let moved = world.set_player_bucket(PlayerId::new(1), 5, sky).unwrap();
    assert_eq!(moved.worlds, [PlayerId::new(1)]);
    assert_eq!(world.player_bucket(PlayerId::new(1)), Some(5));
    assert!(world.set_player_bucket(PlayerId::new(9), 5, sky).is_none());
    let (open, closed) = world.delete_bucket(5, sky).unwrap();
    assert!(open);
    assert_eq!(closed.worlds, [PlayerId::new(1)]);
    assert_eq!(names(&closed.resources), ["routingBucketClosed"]);
    assert_eq!(world.player_bucket(PlayerId::new(1)), Some(0));
    assert!(world.delete_bucket(0, sky).is_err());
}

#[test]
fn buckets_an_idle_bucket_closes_after_its_time() {
    let now = Instant::now();
    let mut world = world(&[], now);
    world.set_bucket_lockdown(3, crate::world::routing::Lockdown::Strict, (Sky::NOON, now));
    let idle = Some(Duration::from_secs(60));
    // Its time counts from when it was first seen empty.
    let first = world.close_idle_buckets(idle, (Sky::NOON, now));
    assert!(first.resources.is_empty());
    let early = world.close_idle_buckets(idle, (Sky::NOON, now + Duration::from_secs(30)));
    assert!(early.resources.is_empty());
    let late = world.close_idle_buckets(idle, (Sky::NOON, now + Duration::from_secs(61)));
    assert_eq!(names(&late.resources), ["routingBucketClosed"]);
}

#[test]
fn seats_a_seat_left_is_kept_for_the_grace_and_then_freed() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let one = PlayerId::new(1);
    world.seats.get_mut(&one).unwrap().left = Some(now);
    world.expire(now + GRACE - Duration::from_secs(1));
    assert!(world.seats.contains_key(&one) && world.players.contains_key(&one));
    world.expire(now + GRACE);
    assert!(!world.seats.contains_key(&one) && !world.players.contains_key(&one));
    assert_eq!(world.name(one), "player 1");
}

#[test]
fn seats_a_player_s_heading_and_velocity_come_from_their_last_pose() {
    use romevi_session::{Action, DRIVER, Ride};
    use std::f32::consts::{FRAC_PI_2, PI};
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let one = PlayerId::new(1);
    let walking = Action {
        velocity: [1.0, 2.0, 0.0],
        ..Action::default()
    };
    let mut posed = |heading: f32, ride: Option<Ride>| {
        let pose = Transform::new([0.0; 3], heading).unwrap();
        let pose = pose.with_action(walking).unwrap().with_ride(ride).unwrap();
        world.players.get_mut(&one).unwrap().motion = Some(Motion {
            sequence: 2,
            transform: Some(pose),
        });
        world.heading_and_velocity(one).unwrap()
    };
    let (west, on_foot) = posed(-FRAC_PI_2, None);
    assert!((west - 270.0).abs() < 1e-3, "{west}");
    assert_eq!(on_foot, [1.0, 2.0, 0.0]);
    let ride = Ride {
        model: MODEL,
        seat: DRIVER,
        position: [0.0; 3],
        rotation: [0.0; 3],
        velocity: [0.0, 9.0, 0.0],
    };
    let (south, riding) = posed(PI, Some(ride));
    assert!((south - 180.0).abs() < 1e-3, "{south}");
    assert_eq!(riding, [0.0, 9.0, 0.0], "a rider moves as their vehicle");
    assert_eq!(
        posed(-1e-9, None).0,
        0.0,
        "a hair below 0 is 0, not a whole turn"
    );
    world.players.get_mut(&one).unwrap().motion = None;
    assert_eq!(world.heading_and_velocity(one), None);
    assert_eq!(world.heading_and_velocity(PlayerId::new(2)), None);
}

#[test]
fn seats_time_online_counts_from_the_join_and_survives_taking_the_seat_back() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let one = PlayerId::new(1);
    let later = now + Duration::from_secs(90);
    assert_eq!(world.time_online(one, later), Some(Duration::from_secs(90)));
    world.seats.get_mut(&one).unwrap().restart((), 7, later);
    let after = later + Duration::from_secs(10);
    assert_eq!(
        world.time_online(one, after),
        Some(Duration::from_secs(100))
    );
    world.seats.get_mut(&one).unwrap().left = Some(after);
    assert_eq!(
        world.time_online(one, after),
        None,
        "no connection holds it"
    );
    assert_eq!(world.time_online(PlayerId::new(2), after), None);
}

#[test]
fn sync_of_an_old_world_keeps_nothing_and_a_stranger_s_is_refused() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let sync = |epoch| Sync {
        epoch,
        sequence: 2,
        ack: 0,
        base: 0,
        sample: None,
        reports: Vec::new(),
    };
    let old = sync(world.world_epoch.wrapping_add(1));
    let synced = world
        .take_sync(PlayerId::new(1), &old, moment(now), Lifetimes::default)
        .unwrap();
    assert!(synced.death.is_none() && synced.view.candidates.is_empty());
    assert!(synced.decisions.resources.is_empty());
    assert_eq!(world.players[&PlayerId::new(1)].motion.unwrap().sequence, 1);
    let current = sync(world.world_epoch);
    world
        .take_sync(PlayerId::new(1), &current, moment(now), Lifetimes::default)
        .unwrap();
    assert_eq!(world.players[&PlayerId::new(1)].motion.unwrap().sequence, 2);
    assert!(matches!(
        world.take_sync(PlayerId::new(2), &current, moment(now), Lifetimes::default),
        Err(Error::Key)
    ));
}

#[test]
fn happenings_a_removal_is_told_to_the_resources() {
    let mut decisions = Decisions::default();
    let number = u64::from(romevi_session::entity::ENTITY_BASE);
    let entity = EntityId::new(number).unwrap();
    let removed = Happening::Removed {
        entity,
        reason: Removal::Deleted,
    };
    told(vec![removed], &mut decisions);
    assert_eq!(names(&decisions.resources), ["romevi:entityRemoved"]);
    assert_eq!(decisions.resources[0].1.args[0]["entity"], number);
    assert!(decisions.orders.is_empty());
}

#[test]
fn condition_is_ordered_to_the_player_s_game_alone_on_change_and_kept_with_the_seat() {
    use romevi_session::entity::player_flag::{FROZEN, INVINCIBLE};
    use romevi_session::order::{Condition, Order};
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0])], now);
    let one = PlayerId::new(1);
    let decisions = world.set_player_condition(one, INVINCIBLE, true).unwrap();
    assert_eq!(
        decisions.orders,
        [(one, Order::Condition(Condition { flags: INVINCIBLE }))]
    );
    // The same again changes nothing and orders nothing.
    let again = world.set_player_condition(one, INVINCIBLE, true).unwrap();
    assert!(again.orders.is_empty());
    let frozen = world.set_player_condition(one, FROZEN, true).unwrap();
    assert_eq!(orders_to(&frozen, 1), ["condition"]);
    assert_eq!(world.player_condition(one), INVINCIBLE | FROZEN);
    // A respawn and a `RESUME` keep it; a new push stream is told it again.
    world.despawned(one);
    assert!(world.placed(one, Transform::new([2.0, 0.0, 0.0], 0.0).unwrap(), now));
    world.seats.get_mut(&one).unwrap().restart((), 7, now);
    assert_eq!(
        world.condition_order(one),
        Some(Order::Condition(Condition {
            flags: INVINCIBLE | FROZEN
        }))
    );
    assert_eq!(world.condition_order(PlayerId::new(2)), None);
    // Gone with the seat.
    world.remove(one);
    assert_eq!(world.player_condition(one), 0);
    assert!(world.set_player_condition(one, FROZEN, false).is_err());
}

#[test]
fn condition_never_sets_a_moving_player_back() {
    use romevi_session::entity::player_flag::{FROZEN, INVINCIBLE};
    use romevi_session::order::{Condition, Order};
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0])], now);
    let one = PlayerId::new(1);
    // Running east, a metre every tenth of a second; what the server keeps after each sample.
    let run = |world: &mut World<()>, sequence: u32| {
        let at = f32::from(u16::try_from(sequence).unwrap());
        let sync = Sync {
            epoch: world.world_epoch,
            sequence,
            ack: 0,
            base: 0,
            sample: Some(romevi_session::state::Packed::pack(
                Transform::new([at, 0.0, 0.0], 0.0).unwrap(),
            )),
            reports: Vec::new(),
        };
        let later = now + Duration::from_millis(100) * sequence;
        let synced = world
            .take_sync(one, &sync, moment(later), Lifetimes::default)
            .unwrap();
        // Nothing for their game: no place, no body, no correction.
        assert!(synced.decisions.orders.is_empty() && synced.decisions.everyone.is_empty());
        world.pose(one).unwrap().position()[0]
    };
    assert_eq!(run(&mut world, 2), 2.0);
    for (flag, on) in [(FROZEN, true), (INVINCIBLE, true), (FROZEN, false)] {
        let decisions = world.set_player_condition(one, flag, on).unwrap();
        // The one targeted order to their own game, and nothing else: their body stays theirs.
        let flags = world.player_condition(one);
        assert_eq!(
            decisions.orders,
            [(one, Order::Condition(Condition { flags }))]
        );
        assert!(decisions.everyone.is_empty() && decisions.worlds.is_empty());
    }
    // The next samples go on from where their game has them.
    assert_eq!(run(&mut world, 3), 3.0);
    assert_eq!(run(&mut world, 4), 4.0);
}

#[test]
fn fights_an_invincible_player_refuses_a_hit_and_takes_no_blast_but_a_resource_s_health_counts() {
    use romevi_session::entity::player_flag::INVINCIBLE;
    use romevi_session::order::Order;
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0])], now);
    let two = PlayerId::new(2);
    world.set_player_condition(two, INVINCIBLE, true).unwrap();
    let claim = crate::world::fights::Claim {
        seen: 10_000,
        weapon: 0x6370_1876,
        origin: [0.0, 0.0, 1.0],
        direction: [1.0, 0.0, 0.0],
        hit: Some(romevi_session::packet::Hit {
            target: 2,
            point: [1.0, 0.0, 1.0],
            bone: 0,
        }),
        shooter: None,
    };
    let decisions = world.shot(&member(1), claim, moment(now), 200).unwrap();
    assert!(decisions.harms.is_empty());
    let refused = decisions.orders.iter().find_map(|(to, order)| match order {
        Order::Refused(refused) if to.get() == 1 => Some(refused.code),
        _ => None,
    });
    assert_eq!(
        refused,
        Some(crate::world::fights::Refusal::Invincible as u32)
    );
    // An explosion beside both hurts the other only.
    let timing = Timing {
        moment: moment(now),
        window: 200,
    };
    let blast = Blast::Explode {
        at: [0.5, 0.0, 0.0],
        kind: 0,
        scale: 1.0,
        owner: None,
    };
    let decisions = world.blast_order("arena", blast, timing);
    let victims: Vec<u64> = decisions
        .harms
        .iter()
        .map(|harm| harm.victim.get())
        .collect();
    assert_eq!(victims, [1]);
    // A harm taken before they were made invincible is neither asked about nor dealt.
    let harm = crate::world::rules::harm::hit(two, PlayerId::new(1), (1, 0), (50.0, 0));
    assert!(world.harm_asked(&harm).is_none());
    assert!(world.harm(&harm, now).orders.is_empty());
    // A resource's health still counts: 0 kills.
    let decisions = world.set_player_health(two, 0.0, now).unwrap();
    assert_eq!(names(&decisions.resources), ["romevi:playerDied"]);
}
