// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The orders' samples the wire pins hold (`packet.to_client.order.<name>`).

use std::collections::BTreeMap;

use romevi_session::{
    features::{self, Features},
    order::{self, Order},
    shared_world::Environment,
};

/// One of each order of the server's.
pub(crate) fn orders() -> Vec<Order> {
    let world = Environment {
        schema: 2,
        id: "0123456789abcdef0123456789abcdef".into(),
        seconds: 43_200,
        weather: 669_657_108,
        revision: 7,
        crowd: 1.0,
        traffic: 0.5,
        telemetry: true,
        bucket: 2,
        frozen: true,
    };
    assert_eq!(world.clone().checked().unwrap(), world);
    let features = Features {
        schema: features::SCHEMA,
        revision: 3,
        map_revealed: true,
        map_idle_entry: false,
        places: BTreeMap::from([("banks".to_owned(), true), ("gun_shops".to_owned(), false)]),
        activities: true,
        world_events: false,
        systems: BTreeMap::from([
            ("phone".to_owned(), false),
            ("weapon_wheel".to_owned(), true),
        ]),
    };
    assert_eq!(features.clone().checked().unwrap(), features);
    vec![
        Order::World(world),
        Order::Features(features),
        Order::Spawn(order::Spawn {
            x: 1.25,
            y: -2.5,
            z: 30.0,
            heading: 0.5,
            token: "ab".repeat(16),
        }),
        Order::SpawnTaken(order::SpawnTaken {
            token: "ab".repeat(16),
        }),
        Order::Teleport(order::Teleport {
            position: [4.0, 5.5, 6.0],
        }),
        Order::GiveWeapon(order::GiveWeapon {
            weapon: 0x1B06_D571,
        }),
        Order::Armour(order::Armour { amount: 100 }),
        Order::Damage(order::Damage {
            target: 2,
            attacker: 1,
            weapon: 0x1B06_D571,
            damage: 25.5,
            health: 150.0,
            dead: false,
            bone: 0x796E,
            cause: Some(order::Cause::Fire),
        }),
        Order::Refused(order::Refused { target: 2, code: 4 }),
        Order::Explosion(order::Explosion {
            kind: 4,
            at: [1.0, 2.0, 3.0],
            scale: 1.0,
            owner: 2,
            weapon: 7,
            projectile: 9,
            vehicle: 0,
        }),
        Order::Projectile(order::Projectile {
            id: 3,
            owner: 2,
            weapon: 7,
            at: [0.0, 0.0, 1.0],
            velocity: [40.0, 0.0, 0.0],
        }),
        Order::Fire(order::Fire {
            at: [5.0, 5.0, 5.0],
            owner: 0,
            player: 2,
            vehicle: 0,
            weapon: 0,
        }),
        Order::BlastRefused(order::BlastRefused {
            claim: order::Claim::Projectile,
            code: 3,
            id: 1,
        }),
        Order::Proposal(order::Proposal {
            reference: 3,
            entity: 1_048_576,
            code: 0,
        }),
        Order::Seat(order::Seat {
            entity: 1_048_577,
            seat: -1,
            granted: false,
            code: 2,
        }),
        Order::SeatOrder(order::SeatOrder {
            entity: 1_048_577,
            seat: None,
        }),
        Order::Relationships(order::Relationships {
            groups: BTreeMap::from([(1, "GUARDS".to_owned())]),
            relations: vec![(5, 1, 2), (0, 1, 1)],
        }),
        Order::Pickup(order::Pickup {
            entity: 1_048_578,
            granted: true,
            code: 0,
        }),
        Order::Streets(order::Streets {
            on: true,
            empty: false,
            size: 128.0,
            cells: vec![(0, 0), (-1, 2)],
            peds: 12,
            vehicles: 8,
        }),
        Order::StreetAnswer(order::StreetAnswer {
            accepted: vec![(3, 1_048_579)],
            refused: vec![(4, 11)],
        }),
        Order::Appearances(order::Appearances {
            looks: vec![(1_048_580, 0xABCD, None), (1_048_581, 0, Some(4.5))],
        }),
        Order::Animation(order::Animation {
            player: 3,
            clip: Some(romevi_session::clip::Clip::script(
                0xDEAD_BEEF,
                0x1234_5678,
                1,
            )),
            ai_flags: 0,
            duration: 2500,
            elapsed: 400,
        }),
        Order::InteriorSet(order::InteriorSet {
            at: [-990.0, -2700.0, 20.5],
            set: 0x0BAD_CAFE,
            on: true,
        }),
    ]
}
