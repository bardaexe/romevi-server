// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pins of the protocol's bytes (refactor stage S0): one sample of every packet both ways, a
//! sync and a view, in full and as deltas, a datagram, every order of the server's, and the
//! control-frame words it formats or reads, written to
//! `docs/design/refactor/pins/wire.txt` (`name<TAB>value`, one a line; binary as hex).
//!
//! A change here is a change of the protocol. When one is meant, write the file again and
//! commit it with the change:
//!
//! ```text
//! ROMEVI_PIN_WRITE=1 cargo test -p romevi-session --test wire_pins
//! ```
//!
//! Only the crate's public API is used, so the pins hold when the crate is split. The control
//! lines a `romevi_link::Connection` writes (`JOIN`, `RESUME`, `POLL`, `LOADED`, `PUSH`,
//! `INSPECT`, `FILES`, `UI`, `BLOB`, `LISTEN`) need a connection or a stream and are not here.

use std::collections::BTreeMap;

use romevi_session::{
    Action, Combat, DRIVER, Error, FRAME_LIMIT, Gait, MAX_DATA, PlayerId, Ride, Transform, VERSION,
    action, blast, datagram,
    discovery::{self, Info},
    entity::{
        self, Body, Detail, EntityId, Kind, ObjectDetail, PackedBody, PackedEntity, PedDetail,
        Report, Role, Task,
    },
    gameui,
    nui::{UiIndex, dui},
    order,
    packet::{self, Ambient, Appearance, Function, Hit, Page, ToClient, ToServer},
    parse_snapshot, resource,
    state::{self, Packed, Seen, Sync, View},
};
use serde_json::json;

mod common;
use common::{Pins, golden};
#[path = "wire_pins/orders.rs"]
mod orders;
use orders::orders;

const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/design/refactor/pins/wire.txt"
);
const WRITE: &str = "ROMEVI_PIN_WRITE=1 cargo test -p romevi-session --test wire_pins";

// ---- Packets ----

/// Each variant's name; a new variant does not compile until it is named (and pinned) here.
fn to_client_name(packet: &ToClient) -> &'static str {
    match packet {
        ToClient::NuiMessage { .. } => "nui_message",
        ToClient::NuiFocus { .. } => "nui_focus",
        ToClient::NuiReply { .. } => "nui_reply",
        ToClient::Native { .. } => "native",
        ToClient::Define { .. } => "define",
        ToClient::Forget { .. } => "forget",
        ToClient::Run { .. } => "run",
        ToClient::Send { .. } => "send",
        ToClient::Cancel { .. } => "cancel",
        ToClient::UiInteractions { .. } => "ui_interactions",
        ToClient::UiMenu(_) => "ui_menu",
        ToClient::UiMenuRows { .. } => "ui_menu_rows",
        ToClient::UiMenuClose { .. } => "ui_menu_close",
        ToClient::UiDialog { .. } => "ui_dialog",
        ToClient::UiDialogClose { .. } => "ui_dialog_close",
        ToClient::UiNotice { .. } => "ui_notice",
        ToClient::UiNoticeClear { .. } => "ui_notice_clear",
        ToClient::UiObjective { .. } => "ui_objective",
        ToClient::Order(_) => "order",
    }
}

fn to_server_name(packet: &ToServer) -> &'static str {
    match packet {
        ToServer::NuiCallback { .. } => "nui_callback",
        ToServer::NuiReleased { .. } => "nui_released",
        ToServer::NativeResult { .. } => "native_result",
        ToServer::Done { .. } => "done",
        ToServer::Failed { .. } => "failed",
        ToServer::Report { .. } => "report",
        ToServer::Shot { .. } => "shot",
        ToServer::Propose { .. } => "propose",
        ToServer::Seat { .. } => "seat",
        ToServer::Leave { .. } => "leave",
        ToServer::TaskEnded { .. } => "task_ended",
        ToServer::Take { .. } => "take",
        ToServer::Street { .. } => "street",
        ToServer::Appearance { .. } => "appearance",
        ToServer::Explosion(_) => "explosion",
        ToServer::Projectile(_) => "projectile",
        ToServer::Fire(_) => "fire",
        ToServer::Burning { .. } => "burning",
        ToServer::Hooks { .. } => "hooks",
        ToServer::Ended { .. } => "ended",
        ToServer::UiUsed { .. } => "ui_used",
        ToServer::UiMenuSelected { .. } => "ui_menu_selected",
        ToServer::UiMenuHighlighted { .. } => "ui_menu_highlighted",
        ToServer::UiMenuClosed { .. } => "ui_menu_closed",
        ToServer::UiDialogAnswer { .. } => "ui_dialog_answer",
        ToServer::UiSupport(_) => "ui_support",
        ToServer::Spawned(_) => "spawned",
        ToServer::PhoneSupport(_) => "phone_support",
        ToServer::PhoneState { .. } => "phone_state",
        ToServer::PhoneEvent(_) => "phone_event",
        ToServer::LookMade { .. } => "look_made",
        ToServer::AssetsState(_) => "assets_state",
    }
}

fn page_name(page: &Page) -> &'static str {
    match page {
        Page::Message { .. } => "message",
        Page::Focus { .. } => "focus",
        Page::Reply { .. } => "reply",
        Page::Callback { .. } => "callback",
        Page::Release { .. } => "release",
        Page::DuiCreate { .. } => "dui_create",
        Page::DuiSurface { .. } => "dui_surface",
        Page::DuiMessage { .. } => "dui_message",
        Page::DuiDelete { .. } => "dui_delete",
    }
}

fn function() -> Function {
    let source = "function(x) return x + 1 end".to_owned();
    Function {
        hash: Function::hash_of("hud/server.lua", 12, &source),
        source,
        file: "hud/server.lua".into(),
        line: 12,
        names: vec!["AddOne".into()],
    }
}

fn row(label: &str) -> gameui::Row {
    gameui::Row {
        label: label.into(),
        description: "Hot".into(),
        price: "$3".into(),
        category: "Drinks".into(),
        disabled: false,
    }
}

fn to_client() -> Vec<ToClient> {
    vec![
        ToClient::NuiMessage {
            resource: "hud".into(),
            data: json!({"action": "open", "n": 1}),
        },
        ToClient::NuiFocus {
            resource: "hud".into(),
            focus: true,
            cursor: false,
        },
        ToClient::NuiReply {
            id: 7,
            status: 200,
            body: json!({"ok": true}),
        },
        ToClient::Native {
            id: 3,
            name: "SET_ENTITY_COORDS".into(),
            args: vec![json!(1), json!(2.5), json!("x"), json!(false)],
            resource: Some("hud".into()),
        },
        ToClient::Define {
            resource: "hud".into(),
            function: function(),
        },
        ToClient::Forget {
            resource: "hud".into(),
        },
        ToClient::Run {
            resource: "hud".into(),
            task: 11,
            function: function().hash,
            args: vec![json!(41)],
        },
        ToClient::Send {
            resource: "hud".into(),
            task: 11,
            data: json!([1, 2]),
        },
        ToClient::Cancel {
            resource: "hud".into(),
            task: 11,
        },
        ToClient::UiInteractions {
            set: vec![
                gameui::Interaction {
                    id: 1,
                    target: gameui::Target::Position([1.0, 2.0, 3.0]),
                    label: "Open".into(),
                    hold: 500,
                    radius: 2.5,
                    facing: true,
                    on_foot: false,
                },
                gameui::Interaction {
                    id: 2,
                    target: gameui::Target::Entity {
                        id: 1_048_577,
                        offset: [0.0, 0.0, 1.0],
                    },
                    label: "Enter".into(),
                    hold: 0,
                    radius: 1.5,
                    facing: false,
                    on_foot: true,
                },
                gameui::Interaction {
                    id: 3,
                    target: gameui::Target::Player {
                        id: 4,
                        offset: [0.5, 0.0, 0.0],
                    },
                    label: "Greet".into(),
                    hold: 200,
                    radius: 3.0,
                    facing: true,
                    on_foot: true,
                },
            ],
            remove: vec![9, 10],
        },
        ToClient::UiMenu(gameui::Menu {
            serial: 5,
            title: "Coffee".into(),
            rows: vec![
                row("Espresso"),
                gameui::Row {
                    label: "Sold out".into(),
                    disabled: true,
                    ..gameui::Row::default()
                },
            ],
            highlight: 1,
            at: Some([10.0, 20.0, 30.0]),
        }),
        ToClient::UiMenuRows {
            serial: 6,
            before: 5,
            rows: vec![row("Latte")],
        },
        ToClient::UiMenuClose { serial: 6 },
        ToClient::UiDialog {
            id: 2,
            title: "Sure?".into(),
            text: "Buy it".into(),
            choices: vec!["Yes".into(), "No".into()],
        },
        ToClient::UiDialogClose { id: 2 },
        ToClient::UiNotice {
            kind: "toast".into(),
            title: "Bank".into(),
            text: "Paid $5".into(),
            ms: Some(4000),
        },
        ToClient::UiNoticeClear {
            kind: Some("tip".into()),
        },
        ToClient::UiObjective {
            text: Some("Find the car".into()),
        },
    ]
}

fn to_server() -> Vec<ToServer> {
    vec![
        ToServer::NuiCallback {
            resource: "hud".into(),
            name: "close".into(),
            id: 8,
            body: json!({"why": "done"}),
        },
        ToServer::NuiReleased {
            resource: "hud".into(),
        },
        ToServer::NativeResult {
            id: 3,
            error: Some("refused".into()),
            results: vec![json!(1), json!([1.5, 2.0, 3.0])],
        },
        ToServer::Done {
            task: 11,
            results: vec![json!(42)],
        },
        ToServer::Failed {
            task: 12,
            error: "hud/server.lua:12: boom".into(),
        },
        ToServer::Report {
            task: 11,
            data: json!({"step": 2}),
        },
        ToServer::Shot {
            seen: 1200,
            weapon: 0x1B06_D571,
            origin: [1.0, 2.0, 3.0],
            direction: [0.0, 1.0, 0.0],
            hit: Some(Hit {
                target: 4,
                point: [1.0, 12.0, 3.5],
                bone: 0x796E,
            }),
            shooter: Some(1_048_600),
        },
        ToServer::Propose {
            reference: 77,
            model: 0x1234_5678,
            position: [100.0, -200.0, 30.0],
            rotation: [0.0, 0.0, 90.0],
            velocity: [5.0, 0.0, 0.0],
            engine: 900.0,
            body: 750.0,
            flags: entity::status::ENGINE | entity::status::LIGHTS,
            seat: DRIVER,
        },
        ToServer::Seat {
            entity: 1_048_577,
            seat: 0,
        },
        ToServer::Leave { entity: 1_048_577 },
        ToServer::TaskEnded {
            entity: 1_048_578,
            number: 3,
        },
        ToServer::Take { entity: 1_048_579 },
        ToServer::Street {
            entities: vec![
                Ambient {
                    reference: 1,
                    kind: Kind::Vehicle.code(),
                    model: 0xABCD,
                    position: [1.0, 2.0, 3.0],
                    rotation: [0.0, 0.0, 45.0],
                    velocity: [0.0, 2.5, 0.0],
                    engine: 1000.0,
                    body: 1000.0,
                    flags: entity::status::PARKED,
                    seat: None,
                    appearance: Appearance {
                        outfit: 0,
                        dirt: Some(4.5),
                    },
                },
                Ambient {
                    reference: 2,
                    kind: Kind::Ped.code(),
                    model: 0xBEEF,
                    position: [1.5, 2.0, 3.0],
                    rotation: [0.0; 3],
                    velocity: [0.0; 3],
                    engine: 200.0,
                    body: 0.0,
                    flags: 0,
                    seat: Some((1, DRIVER)),
                    appearance: Appearance {
                        outfit: 3,
                        dirt: None,
                    },
                },
            ],
        },
        ToServer::Appearance {
            entities: vec![1_048_580, 1_048_581],
        },
        ToServer::Explosion(blast::Explosion {
            seen: 1200,
            kind: 4,
            at: [10.0, -20.5, 31.0],
            scale: 2.0,
            own: true,
            weapon: 0x9C77_67FE,
            projectile: Some(3),
            vehicle: Some(1_048_577),
        }),
        ToServer::Projectile(blast::Launch {
            id: 3,
            weapon: 0x9C77_67FE,
            at: [0.0, 0.0, 1.5],
            velocity: [0.0, 40.0, 2.0],
        }),
        ToServer::Fire(blast::Ignition {
            at: [1.0, 2.0, 3.0],
            on: blast::Burning::Player,
            player: Some(2),
            vehicle: None,
            own: true,
            weapon: 0x7F7497E5,
        }),
        ToServer::Burning { burning: true },
        ToServer::Hooks { on: true },
        ToServer::Ended {
            reason: "native fault".into(),
            resource: Some("hud".into()),
            native: Some("GET_ENTITY_COORDS".into()),
        },
        ToServer::UiUsed { id: 1 },
        ToServer::UiMenuSelected { serial: 5, row: 0 },
        ToServer::UiMenuHighlighted { serial: 5, row: 1 },
        ToServer::UiMenuClosed {
            serial: 5,
            reason: gameui::Closed::Busy,
        },
        ToServer::UiDialogAnswer {
            id: 2,
            choice: Some(1),
        },
        ToServer::UiSupport(gameui::Support {
            interactions: true,
            menu: true,
            notices: false,
            objective: true,
        }),
        ToServer::Spawned(order::Spawned {
            token: "ab".repeat(16),
        }),
        ToServer::PhoneSupport(romevi_session::phone::Support {
            apps: true,
            pictures: false,
        }),
        ToServer::PhoneState { state: 9 },
        ToServer::PhoneEvent(romevi_session::phone::Event {
            kind: romevi_session::phone::Kind::Selected,
            app: romevi_session::phone::Target::App(2),
            row: 4,
            list: false,
            album: Some(1),
        }),
        ToServer::LookMade {
            token: 7,
            made: true,
            missing: vec![0x9656_D27C],
        },
        ToServer::AssetsState(romevi_session::assets::state::Report {
            state: romevi_session::assets::state::State::Downloading,
            bytes: 1_048_576,
            total: 4_194_304,
            failure: None,
        }),
    ]
}

fn pages() -> Vec<Page> {
    vec![
        Page::Message {
            resource: "hud".into(),
            data: json!({"show": true}),
        },
        Page::Focus {
            resource: "hud".into(),
            focus: true,
            cursor: true,
        },
        Page::Reply {
            id: 4,
            status: 404,
            body: json!(null),
        },
        Page::Callback {
            resource: "hud".into(),
            name: "close".into(),
        },
        Page::Release {
            resource: "hud".into(),
        },
        Page::DuiCreate {
            id: 3,
            resource: "hud".into(),
            page: "ui/screen.html".into(),
            picture: dui::Picture {
                width: 1280,
                height: 720,
                transparent: false,
                fps: 30,
            },
        },
        Page::DuiSurface {
            id: 3,
            name: "wall".into(),
            quad: dui::Quad {
                position: [-990.0, -2700.0, 24.0],
                rotation: [0.0, 0.0, 90.0],
                width: 8.0,
                height: 4.5,
            },
        },
        Page::DuiMessage {
            id: 3,
            data: json!({"clock": "12:00"}),
        },
        Page::DuiDelete { id: 3 },
    ]
}

fn pin_packets(pins: &mut Pins) {
    for packet in to_client() {
        let bytes = packet.encode().unwrap();
        assert_eq!(ToClient::decode(&bytes).unwrap(), packet);
        let text = String::from_utf8(bytes).unwrap();
        pins.text(
            format!("packet.to_client.{}", to_client_name(&packet)),
            text,
        );
    }
    for order in orders() {
        let packet = ToClient::Order(order);
        let bytes = packet.encode().unwrap();
        assert_eq!(ToClient::decode(&bytes).unwrap(), packet);
        let ToClient::Order(order) = &packet else {
            unreachable!()
        };
        let text = String::from_utf8(bytes).unwrap();
        pins.text(format!("packet.to_client.order.{}", order.name()), text);
    }
    for packet in to_server() {
        let bytes = packet.encode().unwrap();
        assert_eq!(ToServer::decode(&bytes).unwrap(), packet);
        let text = String::from_utf8(bytes).unwrap();
        pins.text(
            format!("packet.to_server.{}", to_server_name(&packet)),
            text,
        );
    }
    // Not on the wire: what the in-game runtime hands the framework, as JSON.
    for page in pages() {
        let text = serde_json::to_string(&page).unwrap();
        assert_eq!(serde_json::from_str::<Page>(&text).unwrap(), page);
        pins.text(format!("page.{}", page_name(&page)), text);
    }
    // Several packets in one `DATA` or `PUSH`: one a line.
    let mut data = Vec::new();
    for packet in [&to_server()[1], &to_server()[3]] {
        data.extend_from_slice(&packet.encode().unwrap());
        data.push(b'\n');
    }
    assert_eq!(packet::lines(&data).count(), 2);
    pins.bytes("packet.lines", &data);
}

// ---- Players' and entities' state ----

/// A pose with every part: sprinting while aiming from a car's driver's seat.
fn pose() -> Transform {
    Transform::new([1.0, -2.5, 30.25], 1.0)
        .unwrap()
        .with_action(Action {
            velocity: [4.2, -0.75, 0.5],
            gait: Gait::Sprint,
            flags: action::AIMING | action::SHOOTING | action::IN_VEHICLE,
        })
        .unwrap()
        .with_model(0x6B13_B6B4_3F95_9856)
        .with_ride(Some(Ride {
            model: 0x0000_00A1_B2C3_D4E5,
            seat: DRIVER,
            position: [212.25, -87.5, 14.75],
            rotation: [0.5, -2.25, 179.0],
            velocity: [18.5, -6.25, 0.25],
        }))
        .unwrap()
        .with_combat(Some(Combat {
            weapon: 0x1B06_D571,
            health: 160,
            max_health: 200,
            aim: Some([40.5, -12.25, 31.0]),
        }))
        .unwrap()
}

/// A plain pose: walking crouched, no car, no fight, the phone's home screen in hand.
fn walker() -> Transform {
    Transform::new([-10.0, 5.5, 2.0], -2.0)
        .unwrap()
        .with_action(Action {
            velocity: [1.0, 0.0, 0.0],
            gait: Gait::Walk,
            flags: action::CROUCHING | action::phone_bits(romevi_session::phone::HOME),
        })
        .unwrap()
        .with_model(0x705E_61F2)
}

fn id(n: u32) -> EntityId {
    EntityId::new(u64::from(entity::ENTITY_BASE + n)).unwrap()
}

fn body(at: [f32; 3], heading: f32) -> PackedBody {
    PackedBody::pack(&Body::at(at, heading)).unwrap()
}

fn car(x: f32) -> PackedEntity {
    PackedEntity {
        kind: Kind::Vehicle.code(),
        model: 0x1234_5678_9ABC,
        body: body([x, 2.0, 3.0], 90.0),
        simulator: 4,
        generation: 2,
        seats: vec![(DRIVER, 4), (0, 7)],
        detail: Detail::None,
    }
}

fn ped() -> PackedEntity {
    PackedEntity {
        kind: Kind::Ped.code(),
        model: 0xBEEF,
        body: body([5.0, 6.0, 7.0], -45.0),
        simulator: 7,
        generation: 1,
        seats: vec![],
        detail: Detail::Ped(PedDetail {
            weapon: 0x1B06_D571,
            group: 0x1234,
            max_health: 300,
            flags: entity::ped_flag::INVINCIBLE,
            task: Task::Animation {
                dictionary: "amb@world_human_smoking@male".into(),
                name: "idle_a".into(),
                flags: 49,
                duration: -1,
                ai_flags: 0,
            },
            task_number: 3,
        }),
    }
}

fn door() -> PackedEntity {
    PackedEntity {
        kind: Kind::Object.code(),
        model: 0xD00D,
        body: body([8.0, 9.0, 10.0], 0.0),
        simulator: 0,
        generation: 1,
        seats: vec![],
        detail: Detail::Object(ObjectDetail {
            role: Role::Door,
            flags: entity::object_flag::FROZEN | entity::object_flag::LOCKED,
            door: 0xDEAD_BEEF,
        }),
    }
}

/// A car of the shared streets: the kind byte's high bit.
fn street_car() -> PackedEntity {
    PackedEntity {
        kind: Kind::Vehicle.code() | entity::STREET,
        model: 0xCAFE,
        body: body([-50.0, 60.0, 1.0], 180.0),
        simulator: 7,
        generation: 4,
        seats: vec![],
        detail: Detail::None,
    }
}

fn pin_state(pins: &mut Pins) -> Vec<u8> {
    let sample = Packed::pack(pose());
    let mut moved = sample;
    moved.position[0] = 2.0f32.to_bits();
    moved.heading = moved.heading.wrapping_add(100);

    // A sync in full, with a report of an entity the game simulates.
    let full = Sync {
        epoch: 9,
        sequence: 1,
        ack: 0,
        base: 0,
        sample: Some(sample),
        reports: vec![Report {
            id: id(1),
            generation: 2,
            body: body([10.0, 20.0, 30.0], 45.0),
        }],
    };
    let full_bytes = full.encode(None);
    assert_eq!(Sync::decode(&full_bytes, |_| None).unwrap(), full);
    pins.bytes("state.sync.full", &full_bytes);
    // Its delta against that sample: only the parts that moved.
    let delta = Sync {
        sequence: 2,
        ack: 5,
        base: 1,
        sample: Some(moved),
        reports: vec![],
        ..full.clone()
    };
    let delta_bytes = delta.encode(Some(&sample));
    let baseline = |number: u32| (number == 1).then_some(sample);
    assert_eq!(Sync::decode(&delta_bytes, baseline).unwrap(), delta);
    pins.bytes("state.sync.delta", &delta_bytes);
    // A player out of the world.
    let absent = Sync {
        sequence: 3,
        sample: None,
        reports: vec![],
        ..full.clone()
    };
    let absent_bytes = absent.encode(None);
    assert_eq!(Sync::decode(&absent_bytes, |_| None).unwrap(), absent);
    pins.bytes("state.sync.absent", &absent_bytes);

    // A view in full: two players (one out of the world) and four kinds of entity.
    let view = View {
        number: 1,
        time: 123_456,
        base: 0,
        ack: 1,
        revision: 4,
        epoch: 9,
        players: vec![
            (PlayerId::new(3), Some(sample)),
            (PlayerId::new(5), Some(Packed::pack(walker()))),
            (PlayerId::new(6), None),
        ],
        entities: vec![
            (id(1), Some(car(1.0))),
            (id(2), Some(ped())),
            (id(3), Some(door())),
            (id(4), Some(street_car())),
        ],
    };
    let view_bytes = view.encode(None);
    assert_eq!(View::decode(&view_bytes, |_| None).unwrap(), view);
    pins.bytes("state.view.full", &view_bytes);
    // Its delta: a player and the car moved, the door went, a new car came; the rest at rest.
    let seen: Seen = view.seen(None);
    let mut opened = door();
    opened.detail = Detail::Object(ObjectDetail::new(Role::Pickup, 0));
    let next = View {
        number: 2,
        time: 123_506,
        base: 1,
        ack: 2,
        players: vec![
            (PlayerId::new(3), Some(moved)),
            (PlayerId::new(5), Some(Packed::pack(walker()))),
        ],
        entities: vec![
            (id(1), Some(car(5.0))),
            (id(3), None),
            (id(5), Some(car(9.0))),
        ],
        ..view.clone()
    };
    let next_bytes = next.encode(Some(&seen));
    let lookup = |number: u32| (number == 1).then(|| seen.clone());
    let read = View::decode(&next_bytes, lookup).unwrap();
    assert_eq!(read, next);
    let after = read.seen(Some(&seen));
    assert_eq!(after.entities.len(), 4);
    assert!(!after.entities.contains_key(&id(3)));
    pins.bytes("state.view.delta", &next_bytes);
    // An entity whose detail alone changed.
    let detail = View {
        number: 3,
        base: 1,
        players: vec![],
        entities: vec![(id(3), Some(opened.clone()))],
        ..view.clone()
    };
    let detail_bytes = detail.encode(Some(&seen));
    assert_eq!(View::decode(&detail_bytes, lookup).unwrap(), detail);
    pins.bytes("state.view.detail", &detail_bytes);
    full_bytes
}

fn pin_datagrams(pins: &mut Pins, sync: &[u8]) {
    let packet = datagram::Packet {
        lane: datagram::MOTION,
        response: false,
        sequence: 7,
        part: 0,
        count: 1,
        payload: sync,
    };
    let bytes = datagram::encode(&packet).unwrap();
    assert_eq!(datagram::decode(&bytes).unwrap(), packet);
    pins.bytes("datagram.sync", &bytes);
    let answer = datagram::Packet {
        lane: datagram::MOTION,
        response: true,
        sequence: 7,
        part: 1,
        count: 3,
        payload: &[0xAA, 0xBB, 0xCC],
    };
    let bytes = datagram::encode(&answer).unwrap();
    assert_eq!(datagram::decode(&bytes).unwrap(), answer);
    pins.bytes("datagram.answer_part", &bytes);
    pin_body_pose(pins);
}

/// A body pose of a small rig with a place and a clip, up from its game and down to another.
fn pin_body_pose(pins: &mut Pins) {
    use romevi_session::body_pose::{BodyPose, Place, Rig, Turn, lane};
    use romevi_session::clip::{Clip, ClipSource};
    let pose = BodyPose {
        rig: Rig {
            model: 0x705E_61F2,
            bones: 5,
            print: 0x1234_5678,
        },
        sampled: 4321,
        turns: (0..4)
            .map(|bone| Turn {
                bone,
                rotation: [0.0, 0.0, 0.0, 1.0],
            })
            .chain([Turn {
                bone: 4,
                rotation: [0.5, -0.5, 0.5, 0.5],
            }])
            .collect(),
        places: (0..2)
            .map(|bone| Place {
                bone,
                offset: [0.0, 0.125, 1.0],
            })
            .collect(),
        clips: vec![Clip {
            dictionary: 0xDEAD_BEEF,
            clip: 0x0BAD_F00D,
            phase: 0x4000,
            rate: 100,
            flags: 0,
            source: ClipSource::Observed,
        }],
    };
    let bytes = pose.encode().unwrap();
    assert_eq!(BodyPose::decode(&bytes).unwrap().clips, pose.clips);
    pins.bytes("body_pose.up", &lane::up(9, &bytes).unwrap());
    pins.bytes(
        "body_pose.down",
        &lane::down(PlayerId::new(3), 9, &bytes).unwrap(),
    );
}

// ---- Control frames ----

fn pin_control(pins: &mut Pins) {
    pins.text("protocol.version", VERSION);
    pins.text("limit.frame", FRAME_LIMIT.to_string());
    pins.text("limit.data", MAX_DATA.to_string());
    pins.text("limit.packet", packet::MAX_PACKET.to_string());
    pins.text(
        "limit.datagram",
        format!(
            "header {} chunk {} parts {}",
            datagram::HEADER,
            datagram::CHUNK,
            datagram::MAX_PARTS
        ),
    );
    pins.text(
        "limit.view",
        format!(
            "players {} entities {} reports {} baselines {}",
            state::MAX_VIEW,
            state::MAX_VIEW_ENTITIES,
            state::MAX_REPORTS,
            state::BASELINES
        ),
    );

    // The roster as `STATE` carries it, and as it is read.
    let roster = "STATE free-roam 3 1 4 1:guest:alpha 7:guest:Beta_2";
    let snapshot = parse_snapshot(roster).unwrap();
    pins.text("control.state", roster);
    pins.text("control.state.read", format!("{snapshot:?}"));
    // `ERROR <word>` and what a player is shown for each.
    let errors = [
        Error::BadFrame,
        Error::Version,
        Error::Name,
        Error::Key,
        Error::Launcher,
        Error::Kicked,
        Error::Banned,
        Error::Full,
        Error::Ticket,
        Error::Rate,
        Error::Resource,
        Error::Story,
        Error::Identity,
    ];
    for error in errors {
        let code = error.code();
        let back = Error::from_code(code);
        assert_eq!(back.code(), code);
        pins.text(format!("control.error.{code}"), format!("ERROR {code}"));
        pins.text(format!("error.message.{code}"), error.to_string());
    }

    // What a server says of itself (`SERVER 1 <word>`).
    let info = Info {
        name: "My ROME VI server".into(),
        protocol: VERSION.into(),
        mode: romevi_session::MODE.into(),
        players: 3,
        capacity: 8,
        password: false,
        sign_in: true,
        launcher: true,
        public_key: Some("ab".repeat(32)),
        id: Some("0f8e1a2b-3c4d-4e5f-8a9b-0c1d2e3f4a5b".into()),
    };
    assert!(info.valid());
    let word = discovery::encode(&info).unwrap();
    assert_eq!(discovery::decode::<Info>(&word).unwrap(), info);
    pins.text("discovery.info", word);

    // A page's index (`UI <size> <hash>`, then its bytes by `BLOB`).
    let files = BTreeMap::from([
        ("index.html".to_owned(), b"<html></html>".to_vec()),
        ("app.js".to_owned(), b"console.log(1)".to_vec()),
    ]);
    let index = UiIndex::build("index.html", &files).unwrap();
    let bytes = index.encode().unwrap();
    assert_eq!(UiIndex::parse(&bytes).unwrap(), index);
    pins.text("ui.index", String::from_utf8(bytes.clone()).unwrap());
    pins.text("ui.index.hash", resource::hash(&bytes));
}

#[test]
fn the_protocol_s_bytes_are_as_pinned() {
    let mut pins = Pins::default();
    pin_packets(&mut pins);
    let sync = pin_state(&mut pins);
    pin_datagrams(&mut pins, &sync);
    pin_control(&mut pins);
    golden(GOLDEN, WRITE, &pins.render());
}
