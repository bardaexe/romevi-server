// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::packet::{ToClient, ToServer};
use crate::resource::Event;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// `SKEL_Head`'s tag in this game.
const SKEL_HEAD: u32 = 0x34C5_3E77;
/// A pistol's weapon key.
const PISTOL: u32 = 0x1B06_D571;
/// A street people's male body model, past the signed 64-bit range.
const MALE_BODY: u64 = 0xF696_E2E6_6386_F821;
/// Two of that body's pieces: a head and its eyes.
const HEAD: u32 = 0xE90B_86E6;
const EYES: u32 = 0x9656_D27C;
/// The hash of the game's cash machine blip icon, `blip_ambient_atm`.
const ATM_ICON: u32 = 0xB3A9_1E6D;
/// The hash of the game's colour name `color_red`.
const RED: u32 = 0x333F_C632;

/// A sample of each order, with the event protocol 18 carried it as (the same `json!` as the
/// hand-written code the orders replaced): protocol 19's packet carries the same fields.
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
        blend: None,
        speed: crate::shared_world::DEFAULT_CLOCK_SPEED,
    };
    let features = Features {
        schema: crate::features::SCHEMA,
        revision: 3,
        map_revealed: true,
        places: BTreeMap::from([("banks".to_owned(), true), ("gun_shops".to_owned(), false)]),
        activities: true,
        world_events: false,
        systems: BTreeMap::from([
            ("phone".to_owned(), false),
            ("weapon_wheel".to_owned(), true),
        ]),
        voice: true,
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
                    "schema": 2, "revision": 3, "mapRevealed": true,
                    "places": {"banks": true, "gun_shops": false},
                    "activities": true, "worldEvents": false,
                    "systems": {"phone": false, "weapon_wheel": true},
                    "voice": true,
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
                armour: Some(20.5),
            }),
            old(
                DAMAGE,
                vec![json!({
                    "target": 2u64, "attacker": 1u64, "weapon": PISTOL, "damage": 12.3f32,
                    "health": 87.7f32, "dead": false, "bone": SKEL_HEAD, "armour": 20.5f32,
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
                armour: None,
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
        // New in protocol 20: no old event carried it; its fields are none.
        (
            Order::FlightRecord(FlightRecord {}),
            old(FLIGHT_RECORD, vec![json!({})]),
        ),
        // The phone's orders are new in protocol 20: their "old event" is their fields.
        (
            Order::Phone(crate::phone::Setup {
                apps: vec![crate::phone::App {
                    id: 1,
                    label: "Bank".into(),
                    icon: Some(crate::phone::Icon::Stock("settings".into())),
                    screen: crate::phone::Screen::None,
                    badge: false,
                }],
                hidden: vec!["contacts".into()],
                taken: Vec::new(),
                ..Default::default()
            }),
            old(
                PHONE,
                vec![
                    json!({"apps": [{"id": 1, "label": "Bank", "icon": {"stock": "settings"},
                    "screen": "none"}], "hidden": ["contacts"], "taken": []}),
                ],
            ),
        ),
        (
            Order::PhonePicture(crate::phone::Picture {
                name: "bank.icon".into(),
                png: "iVBORw0KGgo=".into(),
            }),
            old(
                PHONE_PICTURE,
                vec![json!({"name": "bank.icon", "png": "iVBORw0KGgo="})],
            ),
        ),
        // Protocol 20's orders had no event before them: the event here is their fields.
        (
            Order::Look(Become {
                model: MALE_BODY,
                pieces: vec![HEAD, EYES],
                variants: Vec::new(),
                token: 7,
            }),
            old(
                LOOK,
                vec![json!({"model": MALE_BODY, "pieces": [HEAD, EYES], "token": 7u32})],
            ),
        ),
        (
            Order::LookPreview(LookPreview {
                model: MALE_BODY,
                pieces: vec![HEAD],
                variants: Vec::new(),
                position: [x, y, z],
                heading,
                token: 8,
            }),
            old(
                LOOK_PREVIEW,
                vec![json!({
                    "model": MALE_BODY, "pieces": [HEAD], "position": [x, y, z],
                    "heading": heading, "token": 8u32,
                })],
            ),
        ),
        (
            Order::Animation(Animation {
                player: 3,
                clip: Some(crate::clip::Clip::script(0xDEAD_BEEF, 0x1234_5678, 1)),
                ai_flags: 0,
                ik_flags: 0x8000,
                blend_in_ms: 250,
                blend_out_ms: 0,
                duration: -1,
                elapsed: 250,
            }),
            old(
                ANIMATION,
                vec![json!({
                    "player": 3, "aiFlags": 0, "ikFlags": 0x8000, "blendInMs": 250,
                    "blendOutMs": 0, "duration": -1, "elapsed": 250,
                    "clip": {"dictionary": 0xDEAD_BEEFu32, "clip": 0x1234_5678u32, "phase": 0,
                        "rate": 100, "flags": 1, "source": "script"},
                })],
            ),
        ),
        (
            Order::Looks(Looks {
                looks: vec![(1, MALE_BODY, vec![HEAD, EYES]), (2, 0, vec![])],
                variants: Vec::new(),
            }),
            old(
                LOOKS,
                vec![json!({"looks": [[1u64, MALE_BODY, [HEAD, EYES]], [2u64, 0u64, []]]})],
            ),
        ),
        (
            Order::BlipPut(BlipPut {
                resource: "shops".into(),
                blips: vec![marks::Blip {
                    id: 12,
                    position: [x, y, z],
                    sprite: Some(ATM_ICON),
                    scale: 1.5,
                    radius: None,
                    player: Some(3),
                    entity: None,
                    flashing: true,
                    label: Some("Cash machine".into()),
                    colour: Some(RED),
                }],
            }),
            old(
                BLIP_PUT,
                vec![json!({"resource": "shops", "blips": [{
                    "id": 12u32, "position": [x, y, z], "sprite": ATM_ICON, "scale": 1.5f32,
                    "radius": Option::<f32>::None, "player": 3u64, "entity": Option::<u32>::None,
                    "flashing": true, "label": "Cash machine", "colour": RED,
                }]})],
            ),
        ),
        (
            Order::BlipMove(BlipMove {
                blips: vec![(12, [x, y, z])],
            }),
            old(BLIP_MOVE, vec![json!({"blips": [[12u32, [x, y, z]]]})]),
        ),
        (
            Order::BlipDrop(BlipDrop { ids: vec![12, 13] }),
            old(BLIP_DROP, vec![json!({"ids": [12u32, 13u32]})]),
        ),
        (
            Order::MarkerPut(MarkerPut {
                resource: "shops".into(),
                markers: vec![marks::Marker {
                    id: 4,
                    shape: marks::CHEVRON,
                    position: [x, y, z],
                    rotation: [0.0, 0.0, 90.0],
                    radius: 1.5,
                    height: 2.0,
                    colour: RED,
                    alpha: 0.5,
                }],
            }),
            old(
                MARKER_PUT,
                vec![json!({"resource": "shops", "markers": [{
                    "id": 4u32, "shape": marks::CHEVRON, "position": [x, y, z],
                    "rotation": [0.0f32, 0.0f32, 90.0f32], "radius": 1.5f32, "height": 2.0f32,
                    "colour": RED, "alpha": 0.5f32,
                }]})],
            ),
        ),
        (
            Order::MarkerDrop(MarkerDrop { ids: vec![4] }),
            old(MARKER_DROP, vec![json!({"ids": [4u32]})]),
        ),
        (
            Order::MarksClear(MarksClear {
                resource: Some("shops".into()),
            }),
            old(MARKS_CLEAR, vec![json!({"resource": "shops"})]),
        ),
        (
            Order::VehicleLooks(VehicleLooks {
                looks: vec![(1_048_576, 7, vec![HEAD]), (1_048_577, 0, vec![])],
            }),
            old(
                VEHICLE_LOOKS,
                vec![json!({"looks": [[1_048_576u32, 7u32, [HEAD]], [1_048_577u32, 0u32, []]]})],
            ),
        ),
        (
            Order::InteriorSet(InteriorSet {
                at: [1.5, -2.0, 30.0],
                set: 0x0BAD_CAFE,
                on: true,
            }),
            old(
                INTERIOR_SET,
                vec![json!({"at": [1.5f32, -2.0f32, 30.0f32], "set": 0x0BAD_CAFEu32, "on": true})],
            ),
        ),
        // New in protocol 20: no event carried it before; the sample's event is its fields.
        (
            Order::Station(Station {
                name: "Night Drive".into(),
                url: "https://radio.example.com/live.ogg".into(),
            }),
            old(
                STATION,
                vec![json!({"name": "Night Drive", "url": "https://radio.example.com/live.ogg"})],
            ),
        ),
        // New in protocol 21.
        (
            Order::PassThrough(PassThrough {
                everyone: false,
                players: vec![2, 5],
            }),
            old(
                PASS_THROUGH,
                vec![json!({"everyone": false, "players": [2u64, 5u64]})],
            ),
        ),
        // Also new in protocol 21: no event carried it before; the sample's event is its fields.
        (
            Order::WeaponAttachments(WeaponAttachments {
                players: vec![
                    (3, 0x5DD5_E66D, vec![HEAD, 0x0BAD_CAFE]),
                    (4, 0x5DD5_E66D, vec![]),
                ],
            }),
            old(
                WEAPON_ATTACHMENTS,
                vec![
                    json!({"players": [[3u64, 0x5DD5_E66Du32, [HEAD, 0x0BAD_CAFEu32]], [4u64, 0x5DD5_E66Du32, []]]}),
                ],
            ),
        ),
        // New in protocol 24: no event carried it before; the sample's event is its fields.
        (
            Order::SpawnHeld(SpawnHeld { held: true }),
            old(SPAWN_HELD, vec![json!({"held": true})]),
        ),
        // New in protocol 27: no event carried it before; the sample's event is its fields.
        (
            Order::AttributeRanks(AttributeRanks {
                ranks: vec![(30, 80), (31, 0)],
            }),
            old(ATTRIBUTE_RANKS, vec![json!({"ranks": [[30, 80], [31, 0]]})]),
        ),
        // New in protocol 27: no event carried it before; the sample's event is its fields.
        (
            Order::Carries(Carries {
                pairs: vec![(2, 5), (7, 3)],
            }),
            old(
                CARRIES,
                vec![json!({"pairs": [[2u64, 5u64], [7u64, 3u64]]})],
            ),
        ),
        // New in protocol 27: no event carried it before; the sample's event is its fields.
        (
            Order::Spectate(Spectate {
                on: true,
                at: [10.0, -20.5, 31.0],
                look: Some([12.0, -18.0, 30.0]),
                player: 0,
                entity: 0,
            }),
            old(
                SPECTATE,
                vec![
                    json!({"on": true, "at": [10.0, -20.5, 31.0], "look": [12.0, -18.0, 30.0], "player": 0u64, "entity": 0u32}),
                ],
            ),
        ),
        // New in protocol 27: no event carried it before; the sample's event is its fields.
        (
            Order::Sits(Sits {
                players: vec![
                    (
                        3,
                        Some(crate::sit::Sit {
                            scenario: 0x0BAD_CAFE,
                            at: [1.5, -2.0, 30.25],
                            heading: 90.0,
                        }),
                    ),
                    (4, None),
                ],
            }),
            old(
                SITS,
                vec![json!({"players": [
                    [3u64, {"scenario": 0x0BAD_CAFEu32, "at": [1.5, -2.0, 30.25], "heading": 90.0}],
                    [4u64, null],
                ]})],
            ),
        ),
        // New in protocol 27: no event carried it before; the sample's event is its fields.
        (
            Order::Money(Money {
                cash: 1_500,
                bank: 20_000,
            }),
            old(MONEY, vec![json!({"cash": 1_500, "bank": 20_000})]),
        ),
        // New in protocol 27: no event carried it before; the sample's event is its fields.
        (
            Order::PhoneModels(PhoneModels {
                players: vec![(3, crate::phone::MODELS[3]), (4, 0)],
            }),
            old(
                PHONE_MODELS,
                vec![json!({"players": [[3u64, crate::phone::MODELS[3]], [4u64, 0u64]]})],
            ),
        ),
        // New in protocol 27: no event carried it before; the sample's event is its fields.
        (
            Order::MapPart(MapPart {
                part: 0xD2AC_78DD_CC22_801D,
                shown: Some(true),
            }),
            old(
                MAP_PART,
                vec![json!({"part": 0xD2AC_78DD_CC22_801Du64, "shown": true})],
            ),
        ),
        // New in protocol 27: no event carried it before; the sample's event is its fields.
        (
            Order::SceneryHide(SceneryHide {
                model: 0x29D3_6E39_2298_8B3D,
                at: [10.25, -20.5, 30.0],
                hidden: true,
            }),
            old(
                SCENERY_HIDE,
                vec![
                    json!({"model": 0x29D3_6E39_2298_8B3Du64, "at": [10.25f32, -20.5f32, 30.0f32], "hidden": true}),
                ],
            ),
        ),
        // New in protocol 28: no event carried it before; the sample's event is its fields.
        (
            Order::PedLooks(PedLooks {
                looks: vec![(1_048_576, 0x705E_61F2, vec![HEAD]), (1_048_577, 0, vec![])],
                variants: vec![(1_048_576, vec![(HEAD, 2)])],
            }),
            old(
                PED_LOOKS,
                vec![json!({
                    "looks": [[1_048_576u32, 0x705E_61F2u64, [HEAD]], [1_048_577u32, 0u64, []]],
                    "variants": [[1_048_576u32, [[HEAD, 2u32]]]],
                })],
            ),
        ),
        // New in protocol 27: no event carried it before; the sample's event is its fields.
        (
            Order::Photo(crate::photo::Ask { id: 7, width: 640 }),
            old(PHOTO, vec![json!({"id": 7u64, "width": 640u32})]),
        ),
        // New in protocol 28: no event carried it before; the sample's event is its fields.
        (
            Order::Condition(Condition { flags: 3 }),
            old(CONDITION, vec![json!({"flags": 3u8})]),
        ),
        // New in protocol 29: no event carried it before; the sample's event is its fields. The
        // key above 2^53 keeps all 64 bits.
        (
            Order::TextureReplacements(TextureReplacements {
                entries: vec![TextureReplacement {
                    original: 0xC78E_6FB4_22B9_9E99,
                    texture: "ad_summer".into(),
                }],
            }),
            old(
                TEXTURE_REPLACEMENTS,
                vec![
                    json!({"entries": [{"original": 0xC78E_6FB4_22B9_9E99u64, "texture": "ad_summer"}]}),
                ],
            ),
        ),
        // New in protocol 40: no event carried it before; the sample's event is its fields.
        (
            Order::MapObjects(MapObjects {
                objects: vec![
                    crate::map_object::MapObject {
                        model: 0xF00D_0000_0000_BEEF,
                        position: [12.5, -40.25, 30.0],
                        state: crate::map_object::map_object_state::BROKEN,
                    },
                    crate::map_object::MapObject {
                        model: 7,
                        position: [1.0, 2.0, 3.0],
                        state: 0,
                    },
                ],
            }),
            old(
                MAP_OBJECTS,
                vec![json!({"objects": [
                    {"model": 0xF00D_0000_0000_BEEFu64, "position": [12.5, -40.25, 30.0], "state": 1},
                    {"model": 7u64, "position": [1.0, 2.0, 3.0], "state": 0},
                ]})],
            ),
        ),
    ]
}

/// How many variants [`Order`] has.
const VARIANTS: usize = 53;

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
        Order::FlightRecord(_) => 21,
        Order::Phone(_) => 22,
        Order::PhonePicture(_) => 23,
        Order::Look(_) => 24,
        Order::LookPreview(_) => 25,
        Order::Looks(_) => 26,
        Order::BlipPut(_) => 27,
        Order::BlipMove(_) => 28,
        Order::BlipDrop(_) => 29,
        Order::MarkerPut(_) => 30,
        Order::MarkerDrop(_) => 31,
        Order::MarksClear(_) => 32,
        Order::VehicleLooks(_) => 33,
        Order::Animation(_) => 34,
        Order::InteriorSet(_) => 35,
        Order::Station(_) => 36,
        Order::PassThrough(_) => 37,
        Order::WeaponAttachments(_) => 38,
        Order::SpawnHeld(_) => 39,
        Order::AttributeRanks(_) => 40,
        Order::Carries(_) => 41,
        Order::Spectate(_) => 42,
        Order::Sits(_) => 43,
        Order::Money(_) => 44,
        Order::PhoneModels(_) => 45,
        Order::MapPart(_) => 46,
        Order::SceneryHide(_) => 47,
        Order::Photo(_) => 48,
        Order::PedLooks(_) => 49,
        Order::Condition(_) => 50,
        Order::TextureReplacements(_) => 51,
        Order::MapObjects(_) => 52,
    }
}

/// The fields of `order` as protocol 18's event `old` carried them: most as its one argument;
/// a spawn as its place and its token, the player's own orders as their one value.
fn fields_of(order: &Order, old: &Event) -> Value {
    match order {
        Order::Spawn(_) => {
            let mut place = old.args[0].clone();
            place["token"] = old.args[1].clone();
            place
        }
        Order::SpawnTaken(_) => json!({"token": old.args[0]}),
        Order::Teleport(_) => json!({"position": old.args[0]}),
        Order::GiveWeapon(_) => json!({"weapon": old.args[0]}),
        Order::Armour(_) => json!({"amount": old.args[0]}),
        _ => old.args[0].clone(),
    }
}

#[test]
fn every_order_is_a_packet_of_its_name_and_its_old_event_s_fields() {
    let mut seen = [false; VARIANTS];
    for (order, old) in samples() {
        seen[covered(&order)] = true;
        let packet = ToClient::Order(order.clone());
        let mut value = serde_json::to_value(&packet).unwrap();
        let fields = value.as_object_mut().unwrap();
        assert_eq!(fields.remove("t"), Some(json!("order")));
        assert_eq!(fields.remove("order"), Some(json!(order.name())));
        assert_eq!(value, fields_of(&order, &old), "{}", order.name());
        let bytes = packet.encode().unwrap();
        let back = ToClient::decode(&bytes);
        assert_eq!(back.ok(), Some(packet), "{}", order.name());
    }
    assert!(seen.iter().all(|seen| *seen), "a variant has no sample");
}

#[test]
fn an_animation_without_ik_flags_or_blends_reads_with_none_and_the_default_blends() {
    let animation: Animation = serde_json::from_value(json!({
        "player": 3, "clip": null, "aiFlags": 1, "duration": -1, "elapsed": 0,
    }))
    .unwrap();
    assert_eq!(animation.ik_flags, 0);
    assert_eq!(
        (animation.blend_in_ms, animation.blend_out_ms),
        (crate::clip::DEFAULT_BLEND_MS, crate::clip::DEFAULT_BLEND_MS)
    );
}

#[test]
fn what_is_no_order_is_not_read_as_one() {
    for line in [
        json!({"t": "order", "order": "chat", "text": "hi"}),
        json!({"t": "order", "order": DAMAGE, "target": 2}),
        json!({"t": "order", "order": SPAWN, "x": 1.0, "token": "t"}),
        json!({"t": "order", "order": TELEPORT, "position": [1.0, 2.0]}),
        json!({"t": "order", "order": GIVE_WEAPON, "weapon": -1}),
        json!({"t": "order", "order": BLAST_REFUSED, "claim": "rain", "code": 1, "id": 0}),
        json!({"t": "order", "token": "t"}),
    ] {
        let bytes = serde_json::to_vec(&line).unwrap();
        assert!(ToClient::decode(&bytes).is_err(), "{line}");
    }
}

#[test]
fn the_answer_to_a_spawn_is_its_token_alone() {
    let token = "ef".repeat(16);
    let answer = ToServer::Spawned(Spawned {
        token: token.clone(),
    });
    let bytes = answer.encode().unwrap();
    assert_eq!(
        bytes,
        format!(r#"{{"t":"spawned","token":"{token}"}}"#).as_bytes()
    );
    assert_eq!(ToServer::decode(&bytes).unwrap(), answer);
    for wrong in [
        json!({"t": "spawned", "token": 1}),
        json!({"t": "spawned"}),
        json!({"t": "spawned", "token": ["a", "b"]}),
    ] {
        let bytes = serde_json::to_vec(&wrong).unwrap();
        assert!(ToServer::decode(&bytes).is_err(), "{wrong}");
    }
}

#[test]
fn a_damage_s_cause_is_its_word() {
    for cause in [Cause::Explosion, Cause::Fire] {
        assert_eq!(json!(cause), json!(cause.as_str()));
    }
}

#[test]
fn the_answer_to_a_look_is_its_token_and_what_the_game_refused() {
    let answer = ToServer::LookMade {
        token: 9,
        made: true,
        missing: vec![EYES],
    };
    let bytes = answer.encode().unwrap();
    assert_eq!(
        bytes,
        format!(r#"{{"t":"look.made","token":9,"made":true,"missing":[{EYES}]}}"#).as_bytes()
    );
    assert_eq!(ToServer::decode(&bytes).unwrap(), answer);
    let bare = br#"{"t":"look.made","token":3,"made":false}"#;
    assert_eq!(
        ToServer::decode(bare).unwrap(),
        ToServer::LookMade {
            token: 3,
            made: false,
            missing: vec![],
        }
    );
    for wrong in [
        json!({"t": "look.made", "token": -1, "made": true}),
        json!({"t": "look.made", "made": true}),
        json!({"t": "look.made", "token": 1, "made": true, "missing": [-4]}),
    ] {
        let bytes = serde_json::to_vec(&wrong).unwrap();
        assert!(ToServer::decode(&bytes).is_err(), "{wrong}");
    }
}

#[test]
fn attribute_ranks_out_of_range_are_left_out() {
    let told = AttributeRanks {
        ranks: vec![(0, 0), (40, 100), (41, 50), (12, 101)],
    };
    assert_eq!(told.checked(), vec![(0, 0), (40, 100)]);
}
