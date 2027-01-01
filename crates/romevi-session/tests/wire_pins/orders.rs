// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The orders' samples the wire pins hold (`packet.to_client.order.<name>`).

use std::collections::BTreeMap;

use romevi_session::{
    entity,
    features::{self, Features},
    order::{self, Order},
    phone,
    shared_world::Environment,
    voice_effect::VoiceEffect,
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
        blend: Some(romevi_session::shared_world::Blend {
            from: 916_995_460,
            elapsed_ms: 12_000,
            duration_ms: 30_000,
        }),
        speed: 60.0,
        fuel_use: 0.5,
    };
    assert_eq!(world.clone().checked().unwrap(), world);
    let features = Features {
        sync_every: None,
        aim_assist: None,
        schema: features::SCHEMA,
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
        Order::SpawnHeld(order::SpawnHeld { held: true }),
        Order::Unlocks(order::Unlocks {
            on: vec![0xF238_661C],
            off: vec![7],
        }),
        Order::WorldEvents(order::WorldEvents {
            may_host: true,
            held: vec![(1_920_960_125, 1_342_418_883)],
            entities: 24,
        }),
        Order::EventAnswer(order::EventAnswer {
            reference: 3,
            event: None,
            code: 6,
        }),
        Order::EventEntities(order::EventEntities {
            event: 12,
            accepted: vec![(1, 1_048_576)],
            refused: vec![(2, 5)],
        }),
        Order::EventEnd(order::EventEnd {
            event: 12,
            reason: "cancelled".into(),
        }),
        Order::Carries(order::Carries {
            pairs: vec![(2, 5)],
        }),
        Order::Spectate(order::Spectate {
            on: true,
            at: [10.0, -20.5, 31.0],
            look: None,
            player: 3,
            entity: 0,
        }),
        Order::Sits(order::Sits {
            players: vec![
                (
                    3,
                    Some(romevi_session::sit::Sit {
                        scenario: 0x0BAD_CAFE,
                        at: [1.5, -2.0, 30.25],
                        heading: 90.0,
                    }),
                ),
                (4, None),
            ],
        }),
        Order::Ammo(order::Ammo {
            fresh: true,
            weapons: vec![(0x6370_1876, 30)],
            types: vec![(0x0BAD_CAFE, -12)],
        }),
        Order::Money(order::Money {
            cash: 1_500,
            bank: 20_000,
        }),
        Order::MapPart(order::MapPart {
            part: 0xD2AC_78DD_CC22_801D,
            shown: Some(false),
        }),
        Order::MapBounds(order::MapBounds {
            boxes: vec![[[29_000.0, -29_500.0, -50.0], [29_800.0, -28_000.0, 600.5]]],
        }),
        Order::SceneryHide(order::SceneryHide {
            model: 0x29D3_6E39_2298_8B3D,
            at: [-990.25, -2700.0, 20.5],
            hidden: true,
        }),
        Order::Photo(romevi_session::photo::Ask {
            id: 7,
            width: 640,
            camera: Some(romevi_session::photo::Camera {
                from: [-990.25, -2700.0, 25.5],
                look_at: [-980.0, -2700.0, 20.0],
                field_of_view: 50.0,
            }),
        }),
        Order::Record(romevi_session::record::Ask {
            id: 4,
            kind: romevi_session::capture::Kind::Screen,
            video: Some(romevi_session::screen::Video::default()),
            sound: true,
        }),
        Order::RecordStop(romevi_session::record::Stop { id: 4 }),
        Order::Model(romevi_session::model::Ask {
            model: 0x0123_4567_89AB_CDEF,
        }),
        Order::ParticlePlay(order::ParticlePlay {
            asset: 0x5A1C_0D2E,
            name: 0x0BAD_CAFE,
            position: [1.0, -2.5, 30.25],
            rotation: [0.0, 0.0, 90.0],
            look: order::particles::Look {
                scale: 2.0,
                alpha: 0.5,
                tint: Some([1.0, 0.0, 0.0]),
            },
        }),
        Order::ParticlesPut(order::ParticlesPut {
            effects: vec![order::particles::Looped {
                id: 3,
                asset: 0x5A1C_0D2E,
                name: 0x0BAD_CAFE,
                position: [0.0, 0.0, 1.0],
                rotation: [0.0; 3],
                entity: Some(1_048_576),
                look: order::particles::Look::default(),
            }],
        }),
        Order::ParticlesStop(order::ParticlesStop {
            ids: vec![3, 4],
            at_once: true,
        }),
        Order::TextureReplacements(order::TextureReplacements {
            entries: vec![order::TextureReplacement {
                original: 0xC78E_6FB4_22B9_9E99,
                texture: "ad_summer".into(),
            }],
        }),
        Order::MapObjects(order::MapObjects {
            objects: vec![romevi_session::map_object::MapObject {
                model: 0xF00D_0000_0000_BEEF,
                position: [12.5, -40.25, 30.0],
                state: romevi_session::map_object::map_object_state::BROKEN,
            }],
        }),
        Order::Teleport(order::Teleport {
            position: [4.0, 5.5, 6.0],
        }),
        Order::GiveWeapon(order::GiveWeapon {
            weapon: 0x1B06_D571,
        }),
        Order::TakeWeapon(order::TakeWeapon {
            weapon: 0x1B06_D571,
        }),
        Order::Armour(order::Armour { amount: 100 }),
        Order::AttributeRanks(order::AttributeRanks {
            ranks: vec![(30, 80), (31, 0)],
        }),
        Order::Damage(order::Damage {
            target: 2,
            attacker: 1,
            weapon: 0x1B06_D571,
            damage: 25.5,
            health: 150.0,
            dead: false,
            bone: 0x796E,
            cause: Some(order::Cause::Fire),
            armour: Some(30.0),
        }),
        Order::Refused(order::Refused { target: 2, code: 4 }),
        Order::Spared(order::Spared {
            targets: vec![2, 1_000_004],
        }),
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
        Order::FireOut(order::FireOut {
            at: [5.0, 5.0, 5.0],
            radius: 10.0,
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
        // Out of it, jumping out (protocol 36).
        Order::SeatOrder(order::SeatOrder {
            entity: 1_048_577,
            seat: None,
            jump: true,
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
            clear: Vec::new(),
        }),
        Order::StreetAnswer(order::StreetAnswer {
            accepted: vec![(3, 1_048_579)],
            refused: vec![(4, 11)],
        }),
        Order::Appearances(order::Appearances {
            looks: vec![(1_048_580, 0xABCD, None), (1_048_581, 0, Some(4.5))],
        }),
        Order::FlightRecord(order::FlightRecord {}),
        Order::Phone(phone()),
        Order::PhonePicture(phone::Picture {
            name: "bank.icon".into(),
            png: "iVBORw0KGgoAAAANSUhEUg==".into(),
        }),
        Order::Look(order::Become {
            model: 0xF696_E2E6_6386_F821,
            pieces: vec![0xE90B_86E6, 0x9656_D27C],
            variants: vec![(0x9656_D27C, 0x55AA_1234)],
            height: 187,
            token: 7,
        }),
        Order::LookPreview(order::LookPreview {
            model: 0xF78B_B15D_0A04_C78B,
            pieces: vec![0x9BB2_92B4],
            variants: Vec::new(),
            height: 0,
            position: [1.0, -2.5, 30.25],
            heading: 1.5,
            token: 8,
        }),
        Order::Looks(order::Looks {
            looks: vec![
                (1, 0xF696_E2E6_6386_F821, vec![0xE90B_86E6]),
                (2, 0, vec![]),
            ],
            variants: vec![(1, vec![(0xE90B_86E6, 0x55AA_1234)])],
            heights: vec![(1, 187)],
        }),
        Order::BlipPut(order::BlipPut {
            resource: "shops".to_owned(),
            blips: vec![order::marks::Blip {
                id: 12,
                position: [1.0, -2.5, 30.25],
                sprite: Some(0xB3A9_1E6D),
                scale: 1.5,
                radius: Some(40.0),
                player: None,
                entity: Some(1_048_576),
                flashing: false,
                label: Some("Safe zone: South side".to_owned()),
                colour: Some(0x30A7_7F66),
                every_zoom: true,
            }],
        }),
        Order::BlipMove(order::BlipMove {
            blips: vec![(12, [3.0, 4.0, 5.0])],
        }),
        Order::BlipDrop(order::BlipDrop { ids: vec![12, 13] }),
        Order::MarkerPut(order::MarkerPut {
            resource: "shops".to_owned(),
            markers: vec![order::marks::Marker {
                id: 4,
                shape: order::marks::CYLINDER,
                position: [1.0, -2.5, 30.25],
                rotation: [0.0, 0.0, 45.0],
                radius: 1.5,
                height: 2.0,
                colour: 0x333F_C632,
                alpha: 1.0,
            }],
        }),
        Order::MarkerDrop(order::MarkerDrop { ids: vec![4] }),
        Order::MarksClear(order::MarksClear { resource: None }),
        Order::VehicleLooks(order::VehicleLooks {
            looks: vec![
                (1_048_576, 0x0000_0007, vec![0x0000_0101]),
                (1_048_577, 0, vec![]),
            ],
        }),
        Order::PedLooks(order::PedLooks {
            looks: vec![
                (1_048_578, 0x705E_61F2, vec![0x0000_0101, 0x0000_0202]),
                (1_048_579, 0, vec![]),
            ],
            variants: vec![(1_048_578, vec![(0x0000_0202, 3)])],
            heights: vec![(1_048_578, 162)],
        }),
        Order::VehicleParts(order::VehicleParts {
            vehicles: vec![romevi_session::vehicle_parts::VehicleFitting {
                entity: 1_048_578,
                revision: 3,
                preset: 0x0BAD_F00D,
                fitted: romevi_session::vehicle_parts::PartList(vec![0x1122_3344]),
                on: vec![0x5566_7788],
                off: vec![0x0102_0304],
            }],
        }),
        Order::PedFights(order::PedFights {
            styles: vec![(1_048_578, 0x0BAD_F00D)],
            falls: vec![(1_048_579, 2000)],
        }),
        Order::Animation(order::Animation {
            player: 3,
            clip: Some(romevi_session::clip::Clip::script(
                0xDEAD_BEEF,
                0x1234_5678,
                1,
            )),
            ai_flags: 0,
            ik_flags: 0x8000,
            blend_in_ms: 250,
            blend_out_ms: 500,
            duration: 2500,
            elapsed: 400,
        }),
        Order::InteriorSet(order::InteriorSet {
            at: [-990.0, -2700.0, 20.5],
            set: 0x0BAD_CAFE,
            on: true,
        }),
        Order::Station(order::Station {
            name: "Night Drive".into(),
            url: "https://radio.example.com/live.ogg".into(),
        }),
        Order::PassThrough(order::PassThrough {
            everyone: false,
            players: vec![2, 5],
        }),
        Order::WeaponAttachments(order::WeaponAttachments {
            players: vec![
                (3, 0x5DD5_E66D, vec![0x0000_0101, 0x0000_0202]),
                (4, 0x5DD5_E66D, vec![]),
            ],
        }),
        Order::PhoneModels(order::PhoneModels {
            players: vec![(3, romevi_session::phone::MODELS[0]), (4, 0)],
        }),
        Order::Condition(order::Condition {
            flags: entity::player_flag::INVINCIBLE | entity::player_flag::FROZEN,
        }),
        Order::Tank(order::Tank {
            entity: 1_048_577,
            level: 0.25,
        }),
        Order::VoiceEffects(order::VoiceEffects {
            effects: vec![VoiceEffect {
                id: 3,
                highpass: 350,
                lowpass: 3_000,
                drive: 35,
                noise: 8,
                squelch: 60,
                reverb: 45,
                room: 70,
                fade: 50,
                volume: 130,
            }],
        }),
        Order::Fastened(order::Fastened {
            all: vec![order::Fastening {
                subject: 2,
                target: 3,
                bone: 0x0000_5C01,
                offset: [0.0, 0.5, 0.25],
                rotation: [0.0, 0.0, 180.0],
                collision: false,
            }],
        }),
    ]
}

/// The order `streets` with places kept clear (protocol 42, since its second release): a round
/// one with a floor and a box. The one in [`orders`] has none and keeps the bytes it had.
pub(crate) fn streets_clear() -> Order {
    Order::Streets(order::Streets {
        on: true,
        empty: false,
        size: 128.0,
        cells: vec![(0, 0)],
        peds: 12,
        vehicles: 8,
        clear: vec![
            order::ClearZone::Round {
                center: [-1_000.0, -2_700.0, 20.0],
                radius: 40.0,
                floor: Some(10.0),
                ceiling: None,
            },
            order::ClearZone::Box {
                low: [200.0, -900.0, 25.0],
                high: [260.0, -840.0, 45.5],
            },
        ],
    })
}

/// A setup with each kind of app: one that borrows Settings with a list page, one that borrows
/// the Gallery, one without a screen.
fn phone() -> phone::Setup {
    let settings = phone::Screen::Settings(phone::Rows {
        title: "Maze Bank".into(),
        subtitle: "Balance: $500".into(),
        rows: vec!["Deposit".into(), "Transfers".into(), "Log out".into()],
        section: "Account".into(),
        list: vec!["To Anna".into(), "To Ben".into()],
    });
    let gallery = phone::Screen::Gallery(vec![phone::Album {
        title: "Holiday".into(),
        cover: Some("bank.cover".into()),
        photos: vec!["bank.photo1".into(), "bank.photo2".into()],
    }]);
    let app = |id: u32, label: &str, icon: Option<phone::Icon>, screen, badge| phone::App {
        id,
        label: label.into(),
        icon,
        screen,
        badge,
    };
    phone::Setup {
        apps: vec![
            app(
                1,
                "Bank",
                Some(phone::Icon::Picture("bank.icon".into())),
                settings,
                true,
            ),
            app(
                2,
                "Photos",
                Some(phone::Icon::Stock("gallery".into())),
                gallery,
                false,
            ),
            app(3, "Taxi", None, phone::Screen::None, false),
        ],
        hidden: vec!["news".into()],
        taken: vec!["contacts".into(), "camera".into()],
        badges: vec!["messages".into()],
        disabled: vec!["payments".into()],
    }
}
