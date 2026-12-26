// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A headless player's health, armour, weapon and shots, the time passed in.

use super::trigger::Fire;
use super::*;
use romevi_session::entity::{self, player_flag};
use romevi_session::order::{
    Ammo, Armour, Condition, Damage, GiveWeapon, Refused, SeatOrder, Spawn, TakeWeapon,
};
use romevi_session::packet::ToServer;
use romevi_session::{Combat, Order, PlayerId, Transform, Update, action};
use std::time::Duration;

const ME: PlayerId = PlayerId::new(1);
const OTHER: PlayerId = PlayerId::new(2);
const PISTOL: u32 = 0x6370_1876;
/// Where the other player stands, 10 m east of a bot at the origin.
const THERE: [f32; 3] = [10.0, 0.0, 0.0];
/// The server's time of the views.
const VIEW_TIME: u32 = 7_000;

fn at(step: u32) -> Duration {
    TICK * step
}

fn bot(plan: Plan) -> Pilot {
    let mut pilot = Pilot::new(plan, [0.0; 3]);
    pilot.joined(ME);
    pilot
}

fn damage(target: PlayerId, health: f32, dead: bool) -> Order {
    Order::Damage(Damage {
        target: target.get(),
        attacker: 0,
        weapon: 0,
        damage: 0.0,
        health,
        dead,
        bone: 0,
        cause: None,
        armour: Some(0.0),
    })
}

fn spawn() -> Order {
    Order::Spawn(Spawn {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        heading: 0.0,
        token: "t".into(),
    })
}

fn give() -> Order {
    Order::GiveWeapon(GiveWeapon { weapon: PISTOL })
}

fn rounds(by: i32) -> Order {
    Order::Ammo(Ammo {
        weapons: vec![(PISTOL, by)],
        ..Ammo::default()
    })
}

fn combat(pilot: &mut Pilot, step: u32) -> (Transform, Combat) {
    let pose = pilot.tick(at(step), None).pose;
    (pose, pose.combat().expect("a pose with health"))
}

/// The other player in view at [`THERE`] with `health`.
fn view(health: u16) -> Update {
    let pose = Transform::new(THERE, 0.0)
        .unwrap()
        .with_combat(Some(Combat {
            weapon: 0,
            health,
            max_health: FULL_HEALTH,
            aim: None,
        }))
        .unwrap();
    Update {
        time: VIEW_TIME,
        revision: 0,
        world_epoch: 0,
        players: vec![(OTHER, Some(pose))],
        entities: Vec::new(),
    }
}

fn shots(turn: &pilot::Turn) -> usize {
    let shot = |packet: &&ToServer| matches!(packet, ToServer::Shot { .. });
    turn.send.iter().filter(shot).count()
}

#[test]
fn it_reports_the_health_the_server_says_and_only_its_own() {
    let mut pilot = bot(Plan::Stand);
    let (_, whole) = combat(&mut pilot, 0);
    assert_eq!((whole.health, whole.max_health), (FULL_HEALTH, FULL_HEALTH));
    pilot.heard(&damage(OTHER, 10.0, false), at(1));
    assert_eq!(pilot.health(), FULL_HEALTH, "another player's");
    pilot.heard(&damage(ME, 119.6, false), at(1));
    pilot.heard(&Order::Armour(Armour { amount: 50 }), at(1));
    assert_eq!((pilot.health(), pilot.armour()), (120, 50.0));
    assert_eq!(combat(&mut pilot, 1).1.health, 120);
    // Healed again; and hardly alive is still alive.
    pilot.heard(&damage(ME, 200.0, false), at(2));
    assert_eq!(pilot.health(), 200);
    pilot.heard(&damage(ME, 0.2, false), at(3));
    let (pose, fight) = combat(&mut pilot, 3);
    assert!(fight.health > 0 && !pose.action().has(action::DEAD));
}

#[test]
fn the_dead_lie_still_until_they_are_spawned() {
    let mut pilot = bot(Plan::Walk);
    pilot.heard(&give(), at(0));
    pilot.tick(at(0), None);
    pilot.tick(at(20), None);
    let before = pilot.place().position;
    assert!(route::distance(before, [0.0; 3]) > 0.5, "it walks");
    pilot.heard(&damage(ME, 0.0, true), at(21));
    let lies = 21 + 2 * (FALLS.as_millis() / TICK.as_millis()) as u32;
    for step in 21..lies {
        let (pose, fight) = combat(&mut pilot, step);
        assert!(pose.action().has(action::DEAD) && fight.health == 0);
        // Limp on its way down, as a game's character is.
        let fell = at(step) - at(21) >= FALLS;
        assert_eq!(pose.action().has(action::RAGDOLL), !fell, "step {step}");
        assert_eq!(pose.position(), before);
        assert_eq!(pose.action().velocity, [0.0; 3]);
    }
    pilot.heard(&spawn(), at(lies));
    let (pose, fight) = combat(&mut pilot, lies);
    assert!(!pose.action().has(action::DEAD | action::RAGDOLL));
    assert_eq!((fight.health, fight.weapon), (FULL_HEALTH, 0));
    // And walks again.
    pilot.tick(at(lies + 20), None);
    assert!(route::distance(pilot.place().position, [0.0; 3]) > 0.5);
}

#[test]
fn a_frozen_bot_stands_and_then_goes_on_from_there() {
    let frozen = |flags| Order::Condition(Condition { flags });
    let mut pilot = bot(Plan::Walk);
    pilot.tick(at(0), None);
    pilot.tick(at(20), None);
    let before = pilot.place().position;
    pilot.heard(&frozen(player_flag::FROZEN), at(20));
    for step in 21..60 {
        assert_eq!(pilot.tick(at(step), None).pose.position(), before);
    }
    pilot.heard(&frozen(0), at(60));
    let after = pilot.tick(at(60), None).pose.position();
    let moved = route::distance(after, before);
    let step = route::WALK_SPEED * TICK.as_secs_f32();
    assert!(moved > 0.0 && moved <= step * 1.1, "one step on: {moved}");
}

#[test]
fn a_weapon_given_is_in_its_hand_with_the_rounds_ordered_or_a_first_load() {
    let ammo_type = ToServer::AmmoType {
        weapon: PISTOL,
        ammo: PISTOL,
    };
    let wait = (LOAD_WAIT.as_millis() / TICK.as_millis()) as u32;
    // With rounds: no first load.
    let mut pilot = bot(Plan::Stand);
    assert_eq!(pilot.heard(&give(), at(0)), [ammo_type]);
    assert!(pilot.heard(&rounds(5), at(0)).is_empty(), "said once");
    assert_eq!(combat(&mut pilot, 0).1.weapon, PISTOL);
    assert!(pilot.tick(at(wait), None).send.is_empty());
    // Without: told once, a moment later.
    let mut pilot = bot(Plan::Stand);
    pilot.heard(&give(), at(0));
    assert!(pilot.tick(at(1), None).send.is_empty());
    let load = ToServer::AmmoGained {
        ammo: PISTOL,
        rounds: FIRST_LOAD,
    };
    assert_eq!(pilot.tick(at(wait), None).send, [load]);
    // Its rounds taken and the weapon given again after a spawn: the server's word stands.
    pilot.heard(&rounds(-(FIRST_LOAD as i32)), at(wait + 1));
    pilot.heard(&spawn(), at(wait + 1));
    pilot.heard(&give(), at(wait + 1));
    assert!(pilot.tick(at(wait * 3), None).send.is_empty());
    pilot.heard(
        &Order::TakeWeapon(TakeWeapon { weapon: PISTOL }),
        at(wait * 3),
    );
    assert_eq!(pilot.weapon(), 0);
}

#[test]
fn it_shoots_at_a_living_player_it_sees_as_long_as_it_has_rounds() {
    let every = TICK * 4;
    let mut pilot = bot(Plan::Stand).shooting(Fire {
        target: OTHER,
        every,
    });
    let alive = view(FULL_HEALTH);
    assert_eq!(shots(&pilot.tick(at(0), Some(&alive))), 0);
    assert!(pilot.notes()[0].contains("no weapon"));
    pilot.heard(&give(), at(0));
    pilot.heard(&rounds(2), at(0));
    assert_eq!(shots(&pilot.tick(at(1), None)), 0, "sees nobody");
    assert_eq!(shots(&pilot.tick(at(1), Some(&view(0)))), 0, "dead");
    let turn = pilot.tick(at(1), Some(&alive));
    let [
        ToServer::Shot {
            seen,
            weapon,
            origin,
            direction,
            hit: Some(hit),
            shooter: None,
            pull: 1,
        },
    ] = turn.send[..]
    else {
        panic!("one shot that hit: {:?}", turn.send);
    };
    assert_eq!((seen, weapon, origin), (VIEW_TIME, PISTOL, [0.0; 3]));
    assert_eq!((direction, hit.point), ([1.0, 0.0, 0.0], THERE));
    assert_eq!(hit.target, OTHER.get());
    let action = turn.pose.action();
    assert!(action.has(action::AIMING) && action.has(action::SHOOTING));
    assert_eq!(turn.pose.combat().unwrap().aim, Some(THERE));
    // Between two shots it only aims; then the second round, and none after it.
    let turn = pilot.tick(at(2), Some(&alive));
    assert!(shots(&turn) == 0 && !turn.pose.action().has(action::SHOOTING));
    assert!(turn.pose.action().has(action::AIMING));
    assert_eq!(shots(&pilot.tick(at(5), Some(&alive))), 1);
    pilot.notes();
    assert_eq!(shots(&pilot.tick(at(20), Some(&alive))), 0);
    assert!(pilot.notes()[0].contains("no rounds"));
    // More rounds: on again, but not once it is dead.
    pilot.heard(&rounds(5), at(20));
    assert_eq!(shots(&pilot.tick(at(21), Some(&alive))), 1);
    pilot.heard(&damage(ME, 0.0, true), at(22));
    assert_eq!(shots(&pilot.tick(at(40), Some(&alive))), 0);
}

#[test]
fn it_says_once_that_the_server_refuses_its_hits() {
    let mut pilot = bot(Plan::Stand).shooting(Fire {
        target: OTHER,
        every: TICK,
    });
    let refused = Order::Refused(Refused {
        target: OTHER.get(),
        code: 10,
    });
    pilot.heard(&refused, at(0));
    pilot.heard(&refused, at(1));
    assert_eq!(pilot.notes(), ["the server refuses its hits (code 10)"]);
    let mut taken = damage(OTHER, 150.0, false);
    if let Order::Damage(damage) = &mut taken {
        damage.attacker = ME.get();
    }
    pilot.heard(&taken, at(2));
    assert_eq!(pilot.notes(), ["hit 2: 150 health left"]);
    pilot.heard(&refused, at(3));
    assert_eq!(pilot.notes().len(), 1);
}

#[test]
fn it_shoots_straight_ahead_at_one_it_stands_in_and_says_so_once() {
    let mut pilot = bot(Plan::Stand).shooting(Fire {
        target: OTHER,
        every: TICK * 2,
    });
    pilot.heard(&give(), at(0));
    pilot.heard(&rounds(5), at(0));
    pilot.notes();
    let mut on_it = view(FULL_HEALTH);
    on_it.players[0].1 = on_it.players[0].1.map(|there| {
        Transform::new([0.0; 3], 0.0)
            .unwrap()
            .with_combat(there.combat())
            .unwrap()
    });
    let fired: usize = (0..6)
        .map(|step| {
            let turn = pilot.tick(at(step), Some(&on_it));
            if let Some(ToServer::Shot { direction, .. }) = turn.send.first() {
                // It faces north.
                assert_eq!(*direction, [0.0, 1.0, 0.0]);
            }
            shots(&turn)
        })
        .sum();
    assert_eq!(fired, 3);
    assert_eq!(pilot.notes(), ["shoots at player 2"]);
}

#[test]
fn one_killed_in_a_car_lies_in_its_seat() {
    let car = entity::EntityId::new(u64::from(entity::ENTITY_BASE)).unwrap();
    let mut pilot = bot(Plan::Stand);
    pilot.heard(
        &Order::SeatOrder(SeatOrder {
            entity: car.get(),
            seat: Some(0),
            jump: false,
        }),
        at(0),
    );
    pilot.heard(&damage(ME, 0.0, true), at(1));
    let (pose, fight) = combat(&mut pilot, 1);
    let motion = pose.action();
    assert!(motion.has(action::DEAD) && motion.has(action::IN_VEHICLE) && fight.health == 0);
    assert!(!motion.has(action::RAGDOLL), "the seat holds it");
    assert_eq!(pilot.seated(), Some((car, 0)));
    pilot.heard(&spawn(), at(2));
    let (pose, _) = combat(&mut pilot, 2);
    assert!(!pose.action().has(action::IN_VEHICLE) && pilot.seated().is_none());
}
