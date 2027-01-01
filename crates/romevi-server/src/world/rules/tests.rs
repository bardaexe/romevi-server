// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The world's rules alone: no server, no sockets, a fixed moment. Each test calls a
//! [`World`] method and checks what it decided.
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use romevi_script::Blast;
use romevi_session::entity::{Body, Detail, EntityId, Kind};
use romevi_session::packet::Ambient;
use romevi_session::resource::Event;
use romevi_session::state::Sync;
use romevi_session::{Error, Motion, Player, PlayerId, Transform};

use crate::world::decisions::Decisions;
use crate::world::entities::{Happening, Lifetimes, Origin, Refusal, Removal};
use crate::world::roster::{GRACE, Requester, Seat};
use crate::world::routing::{Sky, Step};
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
        world.file_player(id);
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
pub(super) fn orders_to(decisions: &Decisions, to: u64) -> Vec<&str> {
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
fn fights_a_player_s_armour_is_the_server_s_and_takes_a_blow_first() {
    use crate::world::decisions::Harm;
    use romevi_session::Order;
    use romevi_session::order::{Armour, Damage};
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0])], now);
    let (victim, attacker) = (PlayerId::new(1), PlayerId::new(2));
    // Set by a resource: kept, and ordered to their game alone, in whole units.
    let decisions = world.set_player_armour(victim, 49.6).unwrap();
    assert_eq!(world.player_armour(victim), Some(49.6));
    assert_eq!(
        decisions.orders,
        [(victim, Order::Armour(Armour { amount: 50 }))]
    );
    assert!(world.set_player_armour(PlayerId::new(3), 10.0).is_err());
    assert_eq!(world.player_armour(PlayerId::new(3)), None);
    // A hit of 20 points of a 200 bar is 40: the armour takes 40 of its 49.6.
    let harm = Harm {
        victim,
        attacker: Some(attacker.get()),
        killer: Some(attacker),
        weapon: 7,
        points: 20.0,
        bone: 0,
        cause: None,
        other: attacker,
    };
    let (_, asked) = world.harm_asked(&harm).unwrap();
    assert_eq!(
        (&asked["damage"], &asked["health"], &asked["armourDamage"]),
        (
            &serde_json::json!(0.0),
            &serde_json::json!(200.0),
            &serde_json::json!(40.0)
        )
    );
    let decisions = world.harm(&harm, now);
    let damage = |decisions: &Decisions| match &decisions.orders[0].1 {
        Order::Damage(damage) => damage.clone(),
        other => panic!("{other:?}"),
    };
    let Damage {
        damage: taken,
        health,
        armour,
        dead,
        ..
    } = damage(&decisions);
    assert_eq!((taken, health, dead), (40.0, 200.0, false));
    assert!((armour.unwrap() - 9.6).abs() < 1e-4, "{armour:?}");
    // The next takes the rest of the armour, then health.
    let decisions = world.harm(&harm, now);
    let dealt = damage(&decisions);
    assert_eq!(dealt.armour, Some(0.0));
    assert!((dealt.health - 169.6).abs() < 1e-3, "{}", dealt.health);
    // A spawn gives their game the armour again only while they have some.
    assert_eq!(world.spawn_armour(victim), None);
    world.set_player_armour(victim, 30.0).unwrap();
    assert_eq!(
        world.spawn_armour(victim),
        Some(Order::Armour(Armour { amount: 30 }))
    );
    // A resource's health of 0 kills, and the order says the armour went with the life.
    let decisions = world.set_player_health(victim, 0.0, now).unwrap();
    assert_eq!(damage(&decisions).armour, Some(0.0));
    assert_eq!(world.player_armour(victim), Some(0.0));
    assert!(world.set_player_armour(victim, 10.0).is_err(), "the dead");
}

#[test]
fn fights_a_shot_is_the_seat_holder_s_and_without_a_hit_is_only_heard() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let claim = || crate::world::fights::Claim {
        seen: 0,
        weapon: 0,
        origin: [0.0; 3],
        direction: [1.0, 0.0, 0.0],
        hit: None,
        shooter: None,
        pull: 0,
    };
    let stranger = Requester {
        id: PlayerId::new(1),
        connection: 7,
    };
    assert!(matches!(
        world.shot(
            &stranger,
            claim(),
            moment(now),
            (200, &Default::default(), Default::default())
        ),
        Err(Error::Key)
    ));
    let decisions = world
        .shot(
            &member(1),
            claim(),
            moment(now),
            (200, &Default::default(), Default::default()),
        )
        .unwrap();
    assert!(decisions.orders.is_empty());
    assert_eq!(names(&decisions.resources), ["romevi:playerShot"]);
}

#[test]
fn blasts_a_resource_s_explosion_is_shown_near_it_and_told() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [5000.0, 0.0, 0.0])], now);
    let timing = Timing {
        moment: moment(now),
        window: 200,
        claims: Default::default(),
        sight: Default::default(),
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
    let decisions = world.settle(asked.unwrap(), false, moment(now), Default::default());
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
fn vehicles_an_emergency_vehicle_is_in_its_detail_and_keeps_its_radio() {
    use romevi_session::radio;
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let make = |world: &mut World<()>, kind| {
        world
            .entities
            .create(
                kind,
                MODEL,
                &Body::at([0.0; 3], 0.0),
                Origin::Resource("test".into()),
            )
            .unwrap()
    };
    let car = make(&mut world, Kind::Vehicle);
    let marked = |world: &World<()>| {
        let detail = &world.entities.get(car).unwrap().detail;
        detail.vehicle_detail().emergency
    };
    assert_eq!(world.emergency_of(car), Some(false));
    world.set_emergency(car, true).unwrap();
    assert_eq!(world.emergency_of(car), Some(true));
    assert!(marked(&world));
    // Its radio tuned and left to the games again: still an emergency vehicle.
    world.set_radio(car, radio::OFF).unwrap();
    world.set_radio(car, radio::UNKNOWN).unwrap();
    assert_eq!(world.emergency_of(car), Some(true));
    // An ordinary car again, its radio kept; with nothing decided, no detail at all.
    world.set_radio(car, radio::OFF).unwrap();
    world.set_emergency(car, false).unwrap();
    assert_eq!(world.radio_of(car), Some(radio::OFF));
    world.set_radio(car, radio::UNKNOWN).unwrap();
    assert_eq!(world.entities.get(car).unwrap().detail, Detail::None);
    // Only a vehicle that is there.
    let ped = make(&mut world, Kind::Ped);
    assert_eq!(world.emergency_of(ped), None);
    assert_eq!(world.set_emergency(ped, true), Err(Refusal::Unknown));
    world.entities.remove(car);
    assert_eq!(world.set_emergency(car, true), Err(Refusal::Unknown));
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
    let (_, decisions) = world.add_group("ballas", "gang").unwrap();
    assert_eq!(decisions.everyone.len(), 1);
    // The same group again changes nothing.
    let (_, decisions) = world.add_group("ballas", "gang").unwrap();
    assert!(decisions.everyone.is_empty());
}

#[test]
fn peds_a_ped_s_armour_takes_a_blow_first_and_is_ordered_and_told() {
    use crate::world::peds::Blow;
    use romevi_session::Order;
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let (ped, _) = world
        .create_ped("gang", MODEL, ([0.0; 3], 0.0), LIMITS)
        .unwrap();
    world.set_ped_armour(ped, 50.0).unwrap();
    // 20 points of its 200 bar is 40: all of it on the armour.
    let blow = Blow {
        attacker: 1,
        claimant: PlayerId::new(1),
        weapon: 7,
        points: 20.0,
        bone: 0,
    };
    let hurt = |world: &mut World<()>, points: f32| {
        let mut decisions = Decisions::default();
        world.hurt_ped(ped, Blow { points, ..blow }, now, &mut decisions);
        let Order::Damage(damage) = decisions.orders[0].1.clone() else {
            panic!("{:?}", decisions.orders);
        };
        (damage, decisions.resources)
    };
    let (damage, told) = hurt(&mut world, 20.0);
    assert_eq!(
        (damage.damage, damage.health, damage.armour, damage.dead),
        (40.0, 200.0, Some(10.0), false)
    );
    let hit = &told[0].1.args[0];
    assert_eq!(told[0].1.name, "romevi:pedDamaged");
    assert_eq!(
        (
            &hit["damage"],
            &hit["armourDamage"],
            &hit["armour"],
            &hit["health"]
        ),
        (
            &serde_json::json!(0.0),
            &serde_json::json!(40.0),
            &serde_json::json!(10.0),
            &serde_json::json!(200.0)
        )
    );
    // The server keeps what is left.
    assert_eq!(world.entities.get(ped).unwrap().armour(), 10.0);
    // The armour empties, and the rest comes off the health.
    let (damage, _) = hurt(&mut world, 20.0);
    assert_eq!(
        (damage.health, damage.armour, damage.dead),
        (170.0, Some(0.0), false)
    );
    assert_eq!(world.entities.get(ped).unwrap().health().0, 170.0);
    // A killing blow takes the armour, whatever was left.
    world.set_ped_armour(ped, 80.0).unwrap();
    let (damage, told) = hurt(&mut world, 200.0);
    assert_eq!(
        (damage.health, damage.armour, damage.dead),
        (0.0, Some(0.0), true)
    );
    assert_eq!(told[1].1.name, "romevi:pedDied");
    assert_eq!(world.entities.get(ped).unwrap().armour(), 0.0);
    // A resource's health of 0 takes it too.
    world.set_ped_health(ped, 100.0).unwrap();
    world.set_ped_armour(ped, 30.0).unwrap();
    world.set_ped_health(ped, 0.0).unwrap();
    assert_eq!(world.entities.get(ped).unwrap().armour(), 0.0);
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
fn objects_a_held_door_is_said_where_it_is_until_it_rests() {
    use romevi_session::held_door::{Held, Pace};
    let now = Instant::now();
    let after = |seconds: f32| now + Duration::from_secs_f32(seconds);
    let mut world = world(&[], now);
    let (id, _) = world
        .add_door("doors", (77, MODEL, [0.0; 3]), LIMITS)
        .unwrap();
    let said = |world: &World<()>| world.entities.get(id).unwrap().object().unwrap().held;
    assert_eq!((said(&world), world.door_held(77)), (None, None));
    let four = Some(Duration::from_secs(4));
    world.hold_door(77, (Some(100), four), now).unwrap();
    let timed = |open, from, left| {
        let pace = Pace::Timed { from, left };
        Some(Held { open, pace })
    };
    assert_eq!(said(&world), timed(100, 0, 4000));
    world.entities.maintain(after(1.0), &[], None);
    assert_eq!(said(&world), timed(100, 25, 3000));
    // Turned round on its way: from where it is.
    world.hold_door(77, (Some(0), four), after(2.0)).unwrap();
    assert_eq!(said(&world), timed(0, 50, 4000));
    assert_eq!(world.door_held(77), Some(0));
    world.entities.maintain(after(6.0), &[], None);
    let rest = |open| {
        Some(Held {
            open,
            pace: Pace::Rest,
        })
    };
    assert_eq!(said(&world), rest(0));
    // At once, and as the game does it.
    world
        .hold_door(77, (Some(-50), Some(Duration::ZERO)), after(7.0))
        .unwrap();
    assert_eq!(said(&world), rest(-50));
    world.hold_door(77, (Some(100), None), after(8.0)).unwrap();
    let own = Held {
        open: 100,
        pace: Pace::Own,
    };
    assert_eq!(said(&world), Some(own));
    world.entities.maintain(after(14.0), &[], None);
    assert_eq!(said(&world), rest(100));
    let far = (Some(101), None);
    assert_eq!(world.hold_door(77, far, now), Err(Refusal::State));
    assert_eq!(
        world.hold_door(78, (None, None), now),
        Err(Refusal::Unknown)
    );
    world.hold_door(77, (None, None), after(15.0)).unwrap();
    assert_eq!(said(&world), None);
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
    let decisions = world.settle_street(asked, &BTreeSet::new(), Default::default(), moment(now));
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
fn buckets_the_main_world_s_sky_is_the_server_s_unless_resources_may_set_it() {
    use crate::world::buckets::{MAIN_IS_SERVERS, MainSky};
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [0.0; 3]), (3, [0.0; 3])], now);
    let sky = (Sky::NOON, now);
    world.set_player_bucket(PlayerId::new(3), 5, sky).unwrap();
    type Setter =
        fn(&mut World<()>, u32, MainSky, (Sky, Instant)) -> Result<Decisions, &'static str>;
    let setters: [Setter; 5] = [
        |w, b, main, sky| w.set_bucket_time(b, 600, main, sky),
        |w, b, main, sky| w.freeze_bucket_time(b, true, main, sky),
        |w, b, main, sky| w.set_bucket_speed(b, 2.0, main, sky),
        |w, b, main, sky| w.set_bucket_weather(b, (4, Duration::ZERO), main, sky),
        |w, b, main, sky| {
            let steps = vec![Step {
                weather: 4,
                hours: 1.0,
            }];
            w.set_bucket_weather_plan(b, (steps, Duration::ZERO), main, sky)
        },
    ];
    for set in setters {
        // The server's: refused, and nothing changes.
        let before = world.entities.routing.revision(0);
        assert_eq!(
            set(&mut world, 0, MainSky::Servers, sky).err(),
            Some(MAIN_IS_SERVERS)
        );
        assert_eq!(world.entities.routing.revision(0), before);
        assert_eq!(world.entities.routing.sky(0, Sky::NOON, now), Sky::NOON);
        // Another bucket's is a resource's either way.
        let other = set(&mut world, 5, MainSky::Servers, sky).unwrap();
        assert_eq!(other.worlds, [PlayerId::new(3)]);
        // Resources': bucket 0's players are sent it, not bucket 5's.
        let main = set(&mut world, 0, MainSky::Resources, sky).unwrap();
        assert_eq!(main.worlds, [PlayerId::new(1), PlayerId::new(2)]);
        // Given back to the server: its players are sent the server's once.
        let back = world.release_main_sky();
        assert_eq!(back.worlds, [PlayerId::new(1), PlayerId::new(2)]);
        assert!(world.release_main_sky().worlds.is_empty());
        assert_eq!(world.entities.routing.sky(0, Sky::NOON, now), Sky::NOON);
    }
    // A speed no clock runs at is refused on any bucket.
    for speed in [0.0, -1.0, 1441.0, f32::NAN] {
        assert!(
            world
                .set_bucket_speed(5, speed, MainSky::Resources, sky)
                .is_err()
        );
    }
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
        .take_sync(
            PlayerId::new(1),
            &old,
            moment(now),
            Default::default(),
            Lifetimes::default,
        )
        .unwrap();
    assert!(synced.death.is_none() && synced.view.candidates.is_empty());
    assert!(synced.decisions.resources.is_empty());
    assert_eq!(world.players[&PlayerId::new(1)].motion.unwrap().sequence, 1);
    let current = sync(world.world_epoch);
    world
        .take_sync(
            PlayerId::new(1),
            &current,
            moment(now),
            Default::default(),
            Lifetimes::default,
        )
        .unwrap();
    assert_eq!(world.players[&PlayerId::new(1)].motion.unwrap().sequence, 2);
    assert!(matches!(
        world.take_sync(
            PlayerId::new(2),
            &current,
            moment(now),
            Default::default(),
            Lifetimes::default
        ),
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

/// The pairs a decision told every game, from its last `carries` order.
fn carries_told(decisions: &Decisions) -> Option<Vec<(u64, u64)>> {
    decisions
        .everyone
        .iter()
        .rev()
        .find_map(|order| match order {
            romevi_session::Order::Carries(told) => Some(told.pairs.clone()),
            _ => None,
        })
}

#[test]
fn carries_a_carry_is_checked_kept_told_and_dropped() {
    use crate::world::carries::{CARRY_ENDED, CARRY_STARTED, Refused};
    let now = Instant::now();
    let (one, two, three) = (PlayerId::new(1), PlayerId::new(2), PlayerId::new(3));
    let mut world = world(
        &[(1, [0.0; 3]), (2, [1.0, 1.0, 0.0]), (3, [40.0, 0.0, 0.0])],
        now,
    );
    assert_eq!(
        world.carry(one, three, "rescue", false).err(),
        Some(Refused::Far)
    );
    assert_eq!(
        world.carry(one, PlayerId::new(9), "rescue", false).err(),
        Some(Refused::Gone)
    );
    let carried = world.carry(one, two, "rescue", false).unwrap();
    assert_eq!(carries_told(&carried), Some(vec![(1, 2)]));
    assert_eq!(names(&carried.resources), [CARRY_STARTED]);
    assert_eq!(world.carry_of(two), Some((1, 2)));
    assert_eq!(world.carry_of(one), Some((1, 2)));
    // Busy on both sides.
    assert_eq!(
        world.carry(two, one, "rescue", false).err(),
        Some(Refused::Busy)
    );
    // Nothing broke: a sync's check ends nothing.
    assert!(carries_told(&world.check_carries(false)).is_none());
    let dropped = world.drop_carry(two).unwrap();
    assert_eq!(carries_told(&dropped), Some(Vec::new()));
    assert_eq!(names(&dropped.resources), [CARRY_ENDED]);
    assert_eq!(dropped.resources[0].1.args[2], "dropped");
    assert_eq!(dropped.resources[0].1.args[0]["name"], "player 1");
    assert!(world.drop_carry(two).is_none());
    assert_eq!(world.carry_of(one), None);
}

#[test]
fn carries_end_on_death_leaving_bucket_and_stopped_resource() {
    let now = Instant::now();
    let (one, two) = (PlayerId::new(1), PlayerId::new(2));
    let reason = |decisions: &Decisions| decisions.resources[0].1.args[2].clone();
    let mut world = world(&[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0])], now);
    world.carry(one, two, "rescue", false).unwrap();
    world.set_player_health(two, 0.0, now).unwrap();
    let ended = world.check_carries(false);
    assert_eq!(carries_told(&ended), Some(Vec::new()));
    assert_eq!(reason(&ended), "died");
    let mut world = world_of_two(now);
    world.carry(one, two, "rescue", false).unwrap();
    world.seats.get_mut(&one).unwrap().left = Some(now);
    assert_eq!(reason(&world.check_carries(false)), "left");
    let mut world = world_of_two(now);
    world.carry(one, two, "rescue", false).unwrap();
    let moved = world.set_player_bucket(one, 5, (Sky::NOON, now)).unwrap();
    assert_eq!(reason(&moved), "bucket");
    assert!(world.carries.is_empty());
    let mut world = world_of_two(now);
    world.carry(one, two, "rescue", false).unwrap();
    assert!(world.resource_stopped("other").resources.is_empty());
    assert_eq!(reason(&world.resource_stopped("rescue")), "stopped");
    // Spawning required: a player not spawned is refused, and one taken out ends the carry.
    let mut world = world_of_two(now);
    assert_eq!(
        world.carry(one, two, "rescue", true).err(),
        Some(crate::world::carries::Refused::NotSpawned)
    );
    world.carry(one, two, "rescue", false).unwrap();
    world.despawned(one);
    assert_eq!(reason(&world.check_carries(false)), "left");
}

fn world_of_two(now: Instant) -> World<()> {
    world(&[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0])], now)
}
