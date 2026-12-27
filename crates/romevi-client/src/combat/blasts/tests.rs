// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_game::hooks::{Event, FireTarget, Verdict};
use romevi_game::hooks::{Explosion as Seen, Fire as Burnt, Projectile};
use romevi_session::PlayerId;
use romevi_session::blast::{Burning, Explosion, Ignition, Launch};
use romevi_session::entity::EntityId;
use romevi_session::packet::ToServer;
use serde_json::{Value, json};

use super::claims::{Sighting, decide, measure, sightings};
use super::local::Flying;
use super::local::{ASSUMED_SPEED, CHAIN_TIME, Local};
use super::orders::{Claim, Order, Pending, claim, claims, clear, hooks_status};
use romevi_session::order::{BLAST_REFUSED as REFUSED, EXPLOSION, FIRE, FIRE_OUT, PROJECTILE};

/// The blasts' order in `order`, read as the session thread reads it.
fn read(order: &Option<romevi_session::Order>) -> Option<Order> {
    order.as_ref().and_then(super::orders::read)
}
use super::tick::{
    COPY_RANGE, burning_args, copy_args, explosion_args, fire_args, ground_args, lit_at,
    put_out_args, vector,
};

const ME: u64 = 0x1000;
const ROCKET: u64 = 0x5000;
const CAR: u64 = 0x6000;

fn none() -> BTreeMap<u64, EntityId> {
    BTreeMap::new()
}

fn boom(owner: u64, projectile: u64, at: [f32; 3]) -> Event {
    Event::Explosion {
        explosion: Seen {
            args: 1,
            kind: 4,
            position: at,
            source: 0,
            owner,
            damage_scale: 1.0,
            camera_shake: 1.0,
            audible: true,
            invisible: false,
            projectile,
        },
        verdict: Verdict::Allow,
        ordered: false,
    }
}

fn fire(at: [f32; 3]) -> Event {
    Event::Fire {
        fire: Burnt {
            params: 1,
            target: FireTarget::World,
            entity: 0,
            position: Some(at),
        },
        verdict: Verdict::Allow,
        ordered: false,
    }
}

#[test]
fn the_server_s_blast_orders_are_read_and_anything_else_is_not() {
    let order = |name: &str, body: Value| read(&crate::world::order_from(name, body));
    assert_eq!(
        order(
            EXPLOSION,
            json!({"kind": 4, "at": [1.0, 2.0, 3.0], "scale": 1.0, "owner": 2,
                "weapon": 7, "projectile": 9, "vehicle": 0})
        ),
        Some(Order::Explosion {
            kind: 4,
            at: [1.0, 2.0, 3.0],
            scale: 1.0,
            owner: Some(PlayerId::new(2)),
            weapon: 7,
            projectile: 9,
        })
    );
    assert!(matches!(
        order(
            EXPLOSION,
            json!({"kind": 7, "at": [1, 2, 3], "scale": 1e9, "owner": 0,
                "weapon": 0, "projectile": 0, "vehicle": 0})
        ),
        Some(Order::Explosion {
            owner: None,
            scale: 4.0,
            ..
        })
    ));
    assert_eq!(
        order(
            PROJECTILE,
            json!({"id": 3, "owner": 2, "weapon": 7, "at": [0, 0, 1], "velocity": [40, 0, 0]})
        ),
        Some(Order::Projectile {
            id: 3,
            owner: PlayerId::new(2),
            weapon: 7,
            at: [0.0, 0.0, 1.0],
            velocity: [40.0, 0.0, 0.0],
        })
    );
    assert_eq!(
        order(
            FIRE,
            json!({"at": [5, 5, 5], "owner": 0, "player": 2, "vehicle": 0, "weapon": 0})
        ),
        Some(Order::Fire {
            at: [5.0, 5.0, 5.0],
            owner: None,
            player: Some(PlayerId::new(2)),
            vehicle: 0,
            weapon: 0,
        })
    );
    assert_eq!(
        order(REFUSED, json!({"claim": "projectile", "code": 3, "id": 1})),
        Some(Order::Refused {
            claim: Claim::Projectile,
            code: 3
        })
    );
    for (name, body) in [
        (EXPLOSION, json!({"kind": 4})),
        (EXPLOSION, json!({"kind": 4, "at": [1, 2]})),
        (
            PROJECTILE,
            json!({"id": 3, "owner": 0, "weapon": 7, "at": [0, 0, 0], "velocity": [0, 0, 0]}),
        ),
        (REFUSED, json!({"claim": "weather", "code": 1})),
        (
            romevi_session::order::REFUSED,
            json!({"target": 2, "code": 1}),
        ),
    ] {
        assert_eq!(order(name, body), None, "{name}");
    }
}

#[test]
fn an_explosion_of_this_game_s_is_claimed_and_its_chain_is_not() {
    let mut local = Local::new();
    let now = Instant::now();
    let me = Some(PlayerId::new(1));
    let seen = sightings(
        &[boom(ME, 0, [10.0, 0.0, 0.0]), boom(0, 0, [12.0, 0.0, 0.0])],
        ME,
        |_| None,
        &none(),
    );
    let claims = decide(&mut local, &seen, me, 1, now);
    // The player's own; the second, 2 m from it at once, is its chain (a car it set off).
    assert_eq!(claims.len(), 1);
    let Pending::Explosion(claimed) = claims[0] else {
        panic!("{claims:?}");
    };
    assert!(claimed.own);
    assert_eq!(claimed.at, [10.0, 0.0, 0.0]);
    // Later, a car going off by itself there is its own explosion, nobody's.
    let later = now + CHAIN_TIME + Duration::from_millis(1);
    let claims = decide(
        &mut local,
        &sightings(&[boom(0, 0, [12.0, 0.0, 0.0])], ME, |_| None, &none()),
        me,
        2,
        later,
    );
    assert!(matches!(
        claims.as_slice(),
        [Pending::Explosion(Explosion { own: false, .. })]
    ));
    // The server's orders and stand-ins' blasts are not claimed.
    let mut ordered = boom(0, 0, [500.0, 0.0, 0.0]);
    if let Event::Explosion { ordered: o, .. } = &mut ordered {
        *o = true;
    }
    let mut blocked = boom(0x2000, 0, [600.0, 0.0, 0.0]);
    if let Event::Explosion { verdict, .. } = &mut blocked {
        *verdict = Verdict::Block;
    }
    assert!(
        decide(
            &mut local,
            &sightings(&[ordered, blocked], ME, |_| None, &none()),
            me,
            3,
            later
        )
        .is_empty()
    );
}

#[test]
fn a_launch_is_measured_over_two_frames_and_its_detonation_names_it() {
    let mut local = Local::new();
    let start = Instant::now();
    let me = Some(PlayerId::new(1));
    let launch = Event::Projectile(Projectile {
        component: 0x7000,
        entity: ROCKET,
        owner: ME,
        weapon: 0x9C77_67FE,
    });
    let seen = sightings(&[launch], ME, |_| None, &none());
    assert!(decide(&mut local, &seen, me, 1, start).is_empty());
    // Frame 2: its first place; frame 3, 100 ms later, 4 m on.
    assert!(measure(&mut local, 2, start, |_| Some([0.0, 0.0, 1.0]), None).is_empty());
    let later = start + Duration::from_millis(100);
    let reported = measure(&mut local, 3, later, |_| Some([4.0, 0.0, 1.0]), None);
    assert_eq!(reported.len(), 1);
    assert_eq!(reported[0].at, [0.0, 0.0, 1.0]);
    assert!((reported[0].velocity[0] - 40.0).abs() < 0.01);
    assert_eq!(reported[0].weapon, 0x9C77_67FE);
    // Its detonation, blamed on nobody in the game's eyes, is the player's and names it.
    let claims = decide(
        &mut local,
        &sightings(&[boom(0, ROCKET, [80.0, 0.0, 1.0])], ME, |_| None, &none()),
        me,
        40,
        later,
    );
    assert!(matches!(
        claims.as_slice(),
        [Pending::Explosion(Explosion {
            own: true,
            projectile: Some(id),
            weapon: 0x9C77_67FE,
            ..
        })] if *id == reported[0].id
    ));
    // A launch never seen to move is reported from the camera after a while.
    let other = Event::Projectile(Projectile {
        component: 0x7100,
        entity: 0x5100,
        owner: ME,
        weapon: 1,
    });
    decide(
        &mut local,
        &sightings(&[other], ME, |_| None, &none()),
        me,
        50,
        later,
    );
    let camera = Some(([0.0, 0.0, 1.5], [0.0, 1.0, 0.0]));
    assert!(measure(&mut local, 55, later, |_| None, camera).is_empty());
    let assumed = measure(&mut local, 60, later, |_| None, camera);
    assert_eq!(assumed.len(), 1);
    assert_eq!(assumed[0].velocity, [0.0, ASSUMED_SPEED, 0.0]);
    // Another player's projectile is not followed.
    let theirs = Event::Projectile(Projectile {
        component: 1,
        entity: 2,
        owner: 0x2000,
        weapon: 1,
    });
    assert!(sightings(&[theirs], ME, |_| None, &none()).is_empty());
}

#[test]
fn a_new_fire_is_claimed_and_the_fire_spreading_from_it_is_not() {
    let mut local = Local::new();
    let now = Instant::now();
    let me = Some(PlayerId::new(1));
    let claims = decide(
        &mut local,
        &sightings(&[fire([0.0; 3])], ME, |_| None, &none()),
        me,
        1,
        now,
    );
    assert!(matches!(
        claims.as_slice(),
        [Pending::Fire(Ignition {
            on: Burning::World,
            ..
        })]
    ));
    // Spreading: 6 m on, then 6 m further, never claimed.
    for x in [6.0, 12.0] {
        let claims = decide(
            &mut local,
            &sightings(&[fire([x, 0.0, 0.0])], ME, |_| None, &none()),
            me,
            2,
            now + Duration::from_secs(3),
        );
        assert!(claims.is_empty(), "{x}");
    }
    // The local player catching fire on their own, far from any: on themselves.
    let on_me = Event::Fire {
        fire: Burnt {
            params: 1,
            target: FireTarget::Ped,
            entity: ME,
            position: None,
        },
        verdict: Verdict::Allow,
        ordered: false,
    };
    let claims = decide(
        &mut local,
        &sightings(&[on_me], ME, |_| Some([100.0, 0.0, 0.0]), &none()),
        me,
        3,
        now,
    );
    assert!(matches!(
        claims.as_slice(),
        [Pending::Fire(Ignition {
            on: Burning::Player,
            player: Some(1),
            ..
        })]
    ));
    // A fire near a copy of another player's projectile is the copy's.
    local.copies.push(Flying {
        id: 1,
        owner: PlayerId::new(2),
        at: [500.0, 0.0, 0.0],
        velocity: [10.0, 0.0, 0.0],
        left: now,
    });
    assert!(
        decide(
            &mut local,
            &sightings(&[fire([510.0, 0.0, 0.0])], ME, |_| None, &none()),
            me,
            4,
            now + Duration::from_secs(1),
        )
        .is_empty()
    );
}

#[test]
fn a_shared_vehicle_this_game_simulates_is_named_and_always_claimed() {
    let mut local = Local::new();
    let now = Instant::now();
    let me = Some(PlayerId::new(1));
    let car = EntityId::new(1 << 20).unwrap();
    let simulated = BTreeMap::from([(CAR, car)]);
    // A grenade of the player's, and the shared car beside it going off at once: not its
    // chain, but the car's own explosion, naming it.
    let mut went_off = boom(0, 0, [11.0, 0.0, 0.0]);
    if let Event::Explosion { explosion, .. } = &mut went_off {
        explosion.source = CAR;
        explosion.kind = 7;
    }
    let seen = sightings(
        &[boom(ME, 0, [10.0, 0.0, 0.0]), went_off],
        ME,
        |_| None,
        &simulated,
    );
    let claims = decide(&mut local, &seen, me, 1, now);
    assert!(matches!(
        claims.as_slice(),
        [
            Pending::Explosion(Explosion { vehicle: None, .. }),
            Pending::Explosion(Explosion {
                kind: 7,
                vehicle: Some(id),
                own: false,
                ..
            }),
        ] if *id == u64::from(car.get())
    ));
    // A car this game does not simulate (another's copy) is not named.
    assert!(matches!(
        sightings(&[went_off], ME, |_| None, &none()).as_slice(),
        [Sighting::Explosion { vehicle: None, .. }]
    ));
    // Fire on the car: on a shared vehicle, by its id; on any other, this game's own.
    let on = |entity: u64| Event::Fire {
        fire: Burnt {
            params: 1,
            target: FireTarget::Vehicle,
            entity,
            position: None,
        },
        verdict: Verdict::Allow,
        ordered: false,
    };
    let claims = decide(
        &mut local,
        &sightings(&[on(CAR)], ME, |_| Some([300.0, 0.0, 0.0]), &simulated),
        me,
        2,
        now,
    );
    assert!(matches!(
        claims.as_slice(),
        [Pending::Fire(Ignition {
            on: Burning::Vehicle,
            vehicle: Some(id),
            ..
        })] if *id == u64::from(car.get())
    ));
    let claims = decide(
        &mut local,
        &sightings(&[on(0x6100)], ME, |_| Some([600.0, 0.0, 0.0]), &simulated),
        me,
        3,
        now,
    );
    assert!(matches!(
        claims.as_slice(),
        [Pending::Fire(Ignition {
            on: Burning::Other,
            vehicle: None,
            ..
        })]
    ));
}

#[test]
fn claims_go_out_in_order_with_the_time_of_what_the_game_showed() {
    clear();
    claim(Pending::Launch(Launch {
        id: 1,
        weapon: 7,
        at: [0.0; 3],
        velocity: [1.0, 0.0, 0.0],
    }));
    claim(Pending::Explosion(Explosion {
        seen: 0,
        kind: 4,
        at: [1.0; 3],
        scale: 1.0,
        own: true,
        weapon: 7,
        projectile: Some(1),
        vehicle: None,
    }));
    claim(Pending::Burning(true));
    let sent = claims(4321);
    assert!(matches!(
        sent.as_slice(),
        [
            ToServer::Projectile(Launch { id: 1, .. }),
            ToServer::Explosion(Explosion { seen: 4321, .. }),
            ToServer::Burning { burning: true },
        ]
    ));
    assert!(claims(1).is_empty());
    // Whether the hooks are on is told once a session.
    assert_eq!(hooks_status(), Some(ToServer::Hooks { on: false }));
    assert_eq!(hooks_status(), None);
    clear();
    assert!(hooks_status().is_some());
}

#[test]
fn the_natives_the_orders_call_take_these_arguments() {
    let table = romevi_natives::table();
    let check = |name: &str, args: &[Value]| {
        let native = table.find(name).unwrap_or_else(|| panic!("{name}"));
        romevi_natives::prepare(native, args).unwrap_or_else(|error| panic!("{name}: {error}"));
    };
    let ped = crate::game::entity(0xA1);
    let (native, args) = explosion_args(Some(&ped), 4, [1.0, 2.0, 3.0], 1.0);
    check(native.name(), &args);
    assert_eq!(native.name(), "ADD_OWNED_EXPLOSION");
    let (native, args) = explosion_args(None, 4, [1.0, 2.0, 3.0], 1.0);
    check(native.name(), &args);
    assert_eq!(native.name(), "ADD_EXPLOSION");
    check(
        "SHOOT_SINGLE_BULLET_BETWEEN_COORDS",
        &copy_args(&ped, 7, [0.0; 3], [40.0, 0.0, 0.0]),
    );
    check(
        "START_ENTITY_FIRE",
        &[ped.clone(), json!(1.0), json!(0), json!(0)],
    );
    check("START_SCRIPT_FIRE", &fire_args([1.0; 3]));
    check(
        "GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD",
        &ground_args([1.0; 3]),
    );
    check(
        "_REMOVE_ALL_PROJECTILES_OWNED_BY_PED",
        std::slice::from_ref(&ped),
    );
    check("IS_ENTITY_ON_FIRE", std::slice::from_ref(&ped));
    check("GET_NUMBER_OF_FIRES_IN_RANGE", &burning_args([1.0; 3]));
    check("STOP_FIRE_IN_RANGE", &put_out_args([1.0; 3], 10.0));
    check("EXPLODE_VEHICLE", &[ped, json!(false), json!(true)]);
    // The copy flies the way the launch went, at its speed.
    let args = copy_args(&crate::game::entity(1), 7, [0.0; 3], [0.0, 30.0, 40.0]);
    assert_eq!(args[1], vector([0.0, COPY_RANGE * 0.6, COPY_RANGE * 0.8]));
    assert_eq!(args[7], json!(50.0));
}

#[test]
fn a_fire_put_out_is_read_within_its_radii_and_forgotten_here() {
    let order = |body: Value| read(&crate::world::order_from(FIRE_OUT, body));
    assert_eq!(
        order(json!({"at": [5, 5, 5], "radius": 10})),
        Some(Order::FireOut {
            at: [5.0, 5.0, 5.0],
            radius: 10.0
        })
    );
    // Held to 0.5 to 100 m; a place or a radius that is not a number is no order.
    assert_eq!(
        order(json!({"at": [5, 5, 5], "radius": 500})),
        Some(Order::FireOut {
            at: [5.0, 5.0, 5.0],
            radius: 100.0
        })
    );
    assert_eq!(order(json!({"at": [5, 5], "radius": 10})), None);
    let now = Instant::now();
    let mut local = Local::new();
    local.remember([0.0; 3], false, now);
    local.remember([50.0, 0.0, 0.0], false, now);
    local.forget([1.0, 0.0, 0.0], 10.0);
    assert_eq!(local.fires().collect::<Vec<_>>(), [[50.0, 0.0, 0.0]]);
    // What it forgot no longer covers a fire seen there.
    assert!(!local.consequence([0.0; 3], false, now));
}

/// A player's place is a metre above the ground, and a fire up there burns unseen.
#[test]
fn a_fire_is_lit_on_the_ground_near_its_place() {
    let at = [10.0, 20.0, 3.0];
    assert_eq!(lit_at(at, Some(2.0)), [10.0, 20.0, 2.0]);
    assert_eq!(lit_at(at, Some(3.5)), [10.0, 20.0, 3.5]);
    // Too far down, or none found: where it was asked for.
    assert_eq!(lit_at(at, Some(-30.0)), at);
    assert_eq!(lit_at(at, Some(f32::NAN)), at);
    assert_eq!(lit_at(at, None), at);
}

/// A lasting fire is ordered every few seconds: it must not push the other places out.
#[test]
fn a_fire_ordered_again_is_remembered_once() {
    let now = Instant::now();
    let mut local = Local::new();
    local.remember([50.0, 0.0, 0.0], false, now);
    for _ in 0..1000 {
        local.remember([0.0; 3], false, now);
    }
    assert!(local.consequence([50.0, 0.0, 0.0], false, now));
    assert!(local.consequence([0.0; 3], false, now));
}
