// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::resource::Event;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// `SKEL_Head`'s tag in this game.
const SKEL_HEAD: u32 = 0x34C5_3E77;
/// A pistol's weapon key.
const PISTOL: u32 = 0x1B06_D571;

/// A sample of each order, with the event the server wrote by hand for it before the orders were
/// typed (the same `json!` as the code it replaced).
fn samples() -> Vec<(Order, Event)> {
    let old = |name: &str, args: Vec<Value>| Event::new(name, args).unwrap();
    let world = Environment {
        schema: 2,
        id: "0123456789abcdef0123456789abcdef".into(),
        seconds: 43_200,
        weather: 669_657_108,
        revision: 7,
        crowd: 0.7,
        traffic: 0.5,
        telemetry: true,
        bucket: 2,
        frozen: true,
    };
    let features = Features {
        schema: crate::features::SCHEMA,
        revision: 3,
        map_revealed: true,
        map_idle_entry: false,
        places: BTreeMap::from([("banks".to_owned(), true), ("gun_shops".to_owned(), false)]),
        activities: true,
        world_events: false,
    };
    let (x, y, z, heading) = (1.25f32, -2.1f32, 30.0f32, 0.5f32);
    vec![
        (
            Order::World(world.clone()),
            old(
                WORLD,
                vec![json!({
                    "schema": 2, "id": world.id, "seconds": world.seconds,
                    "weather": world.weather, "revision": world.revision,
                    "crowd": world.crowd, "traffic": world.traffic, "telemetry": true,
                    "bucket": 2, "frozen": true,
                })],
            ),
        ),
        (
            Order::Features(features),
            old(
                FEATURES,
                vec![json!({
                    "schema": 1, "revision": 3, "mapRevealed": true, "mapIdleEntry": false,
                    "places": {"banks": true, "gun_shops": false},
                    "activities": true, "worldEvents": false,
                })],
            ),
        ),
        (
            Order::Spawn(Spawn {
                x: f64::from(x),
                y: f64::from(y),
                z: f64::from(z),
                heading: f64::from(heading),
                token: "ab".repeat(16),
            }),
            old(
                SPAWN,
                vec![
                    json!({"x": f64::from(x), "y": f64::from(y), "z": f64::from(z),
                        "heading": f64::from(heading)}),
                    Value::String("ab".repeat(16)),
                ],
            ),
        ),
        (
            Order::SpawnTaken(SpawnTaken {
                token: "cd".repeat(16),
            }),
            old(SPAWN_TAKEN, vec![Value::String("cd".repeat(16))]),
        ),
        (
            Order::Teleport(Teleport {
                position: [x, y, z],
            }),
            old(TELEPORT, vec![json!([x, y, z])]),
        ),
        (
            Order::GiveWeapon(GiveWeapon { weapon: PISTOL }),
            old(GIVE_WEAPON, vec![json!(PISTOL)]),
        ),
        (
            Order::Armour(Armour { amount: 75 }),
            old(ARMOUR, vec![json!(75i64)]),
        ),
        (
            Order::Damage(Damage {
                target: 2,
                attacker: 1,
                weapon: PISTOL,
                damage: 12.3,
                health: 87.7,
                dead: false,
                bone: SKEL_HEAD,
                cause: None,
            }),
            old(
                DAMAGE,
                vec![json!({
                    "target": 2u64, "attacker": 1u64, "weapon": PISTOL, "damage": 12.3f32,
                    "health": 87.7f32, "dead": false, "bone": SKEL_HEAD,
                })],
            ),
        ),
        (
            Order::Damage(Damage {
                target: 3,
                attacker: 0,
                weapon: 0,
                damage: 40.5,
                health: 0.0,
                dead: true,
                bone: 0,
                cause: Some(Cause::Fire),
            }),
            old(
                DAMAGE,
                vec![json!({
                    "target": 3u64, "attacker": 0u64, "weapon": 0u32, "damage": 40.5f32,
                    "health": 0.0f32, "dead": true, "bone": 0, "cause": "fire",
                })],
            ),
        ),
        (
            Order::Refused(Refused { target: 2, code: 4 }),
            old(REFUSED, vec![json!({"target": 2u64, "code": 4u32})]),
        ),
        (
            Order::Explosion(Explosion {
                kind: 2,
                at: [x, y, z],
                scale: 1.5,
                owner: 4,
                weapon: 0,
                projectile: 9,
                vehicle: 0,
            }),
            old(
                EXPLOSION,
                vec![json!({
                    "kind": 2u32, "at": [x, y, z], "scale": 1.5f32, "owner": 4u64,
                    "weapon": 0u32, "projectile": 9u64, "vehicle": 0u64,
                })],
            ),
        ),
        (
            Order::Projectile(Projectile {
                id: 11,
                owner: 4,
                weapon: PISTOL,
                at: [x, y, z],
                velocity: [0.5, -3.25, 9.8],
            }),
            old(
                PROJECTILE,
                vec![json!({
                    "id": 11u64, "owner": 4u64, "weapon": PISTOL, "at": [x, y, z],
                    "velocity": [0.5f32, -3.25f32, 9.8f32],
                })],
            ),
        ),
        (
            Order::Fire(Fire {
                at: [x, y, z],
                owner: 0,
                player: 5,
                vehicle: 0,
                weapon: 0,
            }),
            old(
                FIRE,
                vec![json!({
                    "at": [x, y, z], "owner": 0u64, "player": 5u64, "vehicle": 0u64,
                    "weapon": 0u32,
                })],
            ),
        ),
        (
            Order::BlastRefused(BlastRefused {
                claim: Claim::Projectile,
                code: 3,
                id: 11,
            }),
            old(
                BLAST_REFUSED,
                vec![json!({"claim": "projectile", "code": 3u32, "id": 11u64})],
            ),
        ),
        (
            Order::Proposal(Proposal {
                reference: 7,
                entity: 1_000_002,
                code: 0,
            }),
            old(
                PROPOSAL,
                vec![json!({"reference": 7u32, "entity": 1_000_002u32, "code": 0})],
            ),
        ),
        (
            Order::Seat(Seat {
                entity: 1_000_002,
                seat: -1,
                granted: false,
                code: 6,
            }),
            old(
                SEAT,
                vec![
                    json!({"entity": 1_000_002u32, "seat": -1i8, "granted": false,
                    "code": 6u32}),
                ],
            ),
        ),
        (
            Order::SeatOrder(SeatOrder {
                entity: 1_000_002,
                seat: Some(0),
            }),
            old(
                SEAT_ORDER,
                vec![json!({"entity": 1_000_002u32, "seat": 0i8})],
            ),
        ),
        (
            Order::SeatOrder(SeatOrder {
                entity: 1_000_002,
                seat: None,
            }),
            old(
                SEAT_ORDER,
                vec![json!({"entity": 1_000_002u32, "seat": Value::Null})],
            ),
        ),
        (
            Order::Relationships(Relationships {
                groups: BTreeMap::from([(7, "COPS".to_owned()), (12, "GANG".to_owned())]),
                relations: vec![(5, 7, 12), (0, 12, 12)],
            }),
            old(
                RELATIONSHIPS,
                vec![json!({
                    "groups": {"7": "COPS", "12": "GANG"},
                    "relations": [[5u8, 7u32, 12u32], [0u8, 12u32, 12u32]],
                })],
            ),
        ),
        (
            Order::Pickup(Pickup {
                entity: 1_000_003,
                granted: true,
                code: 0,
            }),
            old(
                PICKUP,
                vec![json!({"entity": 1_000_003u32, "granted": true, "code": 0})],
            ),
        ),
        (
            Order::Streets(Streets {
                on: true,
                empty: false,
                size: 128.0,
                cells: vec![(-1, 2), (3, 4)],
                peds: 6,
                vehicles: 3,
            }),
            old(
                STREETS,
                vec![json!({
                    "on": true, "empty": false, "size": 128.0f32,
                    "cells": [[-1, 2], [3, 4]], "peds": 6u16, "vehicles": 3u16,
                })],
            ),
        ),
        (
            Order::StreetAnswer(StreetAnswer {
                accepted: vec![(1, 1_000_004)],
                refused: vec![(2, 5)],
            }),
            old(
                STREET_ANSWER,
                vec![json!({"accepted": [[1u32, 1_000_004u32]], "refused": [[2u32, 5u32]]})],
            ),
        ),
        (
            Order::Appearances(Appearances {
                looks: vec![(1_000_004, 3, Some(7.5)), (1_000_005, 0, None)],
            }),
            old(
                APPEARANCES,
                vec![json!({"looks": [
                    json!([1_000_004u32, 3u32, Some(7.5f32)]),
                    json!([1_000_005u32, 0u32, Option::<f32>::None]),
                ]})],
            ),
        ),
    ]
}

/// Every variant once: a new one does not compile until it has a sample above.
fn covered(order: &Order) -> usize {
    match order {
        Order::World(_) => 0,
        Order::Features(_) => 1,
        Order::Spawn(_) => 2,
        Order::SpawnTaken(_) => 3,
        Order::Teleport(_) => 4,
        Order::GiveWeapon(_) => 5,
        Order::Armour(_) => 6,
        Order::Damage(_) => 7,
        Order::Refused(_) => 8,
        Order::Explosion(_) => 9,
        Order::Projectile(_) => 10,
        Order::Fire(_) => 11,
        Order::BlastRefused(_) => 12,
        Order::Proposal(_) => 13,
        Order::Seat(_) => 14,
        Order::SeatOrder(_) => 15,
        Order::Relationships(_) => 16,
        Order::Pickup(_) => 17,
        Order::Streets(_) => 18,
        Order::StreetAnswer(_) => 19,
        Order::Appearances(_) => 20,
    }
}

#[test]
fn every_order_is_its_old_event_to_the_byte_and_reads_back() {
    let samples = samples();
    let mut seen = [false; NAMES.len()];
    for (order, old) in &samples {
        seen[covered(order)] = true;
        let event = order.to_event().unwrap();
        assert_eq!(event.name, NAMES[covered(order)], "{order:?}");
        assert_eq!(
            event.token().unwrap(),
            old.token().unwrap(),
            "{}: the bytes changed",
            event.name
        );
        assert_eq!(Order::from_event(&event).as_ref(), Some(order));
        assert_eq!(Order::from_event(old).as_ref(), Some(order));
    }
    assert!(seen.iter().all(|seen| *seen), "a variant has no sample");
}

#[test]
fn what_is_no_order_is_not_read_as_one() {
    for event in [
        Event::new("chat:message", vec![json!("hi")]).unwrap(),
        Event::new(DAMAGE, vec![json!({"target": 2})]).unwrap(),
        Event::new(DAMAGE, vec![]).unwrap(),
        Event::new(SPAWN, vec![json!({"x": 1.0}), json!("t")]).unwrap(),
        Event::new(TELEPORT, vec![json!([1.0, 2.0])]).unwrap(),
        Event::new(GIVE_WEAPON, vec![json!(-1)]).unwrap(),
        Event::new(
            BLAST_REFUSED,
            vec![json!({"claim": "rain", "code": 1, "id": 0})],
        )
        .unwrap(),
        Event::new(SPAWNED, vec![json!("t")]).unwrap(),
    ] {
        assert_eq!(Order::from_event(&event), None, "{}", event.name);
    }
}

#[test]
fn the_answer_to_a_spawn_is_its_token_alone() {
    let spawned = Spawned {
        token: "ef".repeat(16),
    };
    let event = spawned.to_event().unwrap();
    let old = Event::new(SPAWNED, vec![json!("ef".repeat(16))]).unwrap();
    assert_eq!(event.token().unwrap(), old.token().unwrap());
    assert_eq!(Spawned::from_event(&event), Some(spawned));
    for wrong in [
        Event::new(SPAWNED, vec![json!(1)]).unwrap(),
        Event::new(SPAWNED, vec![json!("a"), json!("b")]).unwrap(),
        Event::new(SPAWN_TAKEN, vec![json!("a")]).unwrap(),
    ] {
        assert_eq!(Spawned::from_event(&wrong), None);
    }
}

#[test]
fn a_damage_s_cause_is_its_word() {
    for cause in [Cause::Explosion, Cause::Fire] {
        assert_eq!(json!(cause), json!(cause.as_str()));
    }
}
