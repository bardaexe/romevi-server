// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The sample of every packet a game sends the server (`packet.to_server.<name>`).

use romevi_session::packet::EventReport;

use super::*;

/// One of each packet, in the order they are pinned.
pub(crate) fn to_server() -> Vec<ToServer> {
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
            pull: 3,
        },
        ToServer::Aim {
            target: Some(1_048_600),
        },
        ToServer::Propose {
            reference: 77,
            model: 0x1234_5678,
            position: [100.0, -200.0, 30.0],
            rotation: [0.0, 0.0, 90.0],
            velocity: [5.0, 0.0, 0.0],
            engine: 900.0,
            body: 750.0,
            // A siren with its lights on and its sound off.
            flags: entity::status::ENGINE
                | entity::status::LIGHTS
                | entity::status::SIREN
                | entity::status::SIREN_MUTED,
            seat: DRIVER,
        },
        ToServer::Seat {
            entity: 1_048_577,
            seat: 0,
        },
        ToServer::Leave { entity: 1_048_577 },
        ToServer::Radio {
            entity: 1_048_577,
            station: romevi_session::radio::OFF,
        },
        ToServer::Dirt {
            entity: 1_048_577,
            dirt: 0.25,
        },
        ToServer::Plate {
            entity: 1_048_577,
            plate: "ROME VI".into(),
        },
        ToServer::Condition {
            entity: 1_048_577,
            doors: 0b10 | 1 << 31,
            tyres: 0b1001,
            windows: 0x801,
            repairs: 3,
        },
        ToServer::Alarm {
            entity: 1_048_577,
            on: true,
        },
        ToServer::FilledUp {
            entity: 1_048_577,
            level: 1.0,
        },
        ToServer::Repaired { entity: 1_048_577 },
        ToServer::Fuel {
            entity: 1_048_577,
            level: 0.25,
            litres: 50,
        },
        ToServer::TaskEnded {
            entity: 1_048_578,
            number: 3,
        },
        ToServer::RideSeat {
            entity: 1_048_578,
            vehicle: 1_048_577,
            seat: 1,
        },
        ToServer::PedSupport(romevi_session::entity::PedSupport { knock_down: false }),
        ToServer::Fitted(romevi_session::vehicle_parts::FittedReading {
            entity: 1_048_578,
            revision: 3,
            parts: romevi_session::vehicle_parts::PartList(vec![0x1122_3344, 0x5566_7788]),
            liveries: [0x5566_7788, 0],
        }),
        ToServer::FittedSupport,
        ToServer::Take { entity: 1_048_579 },
        ToServer::Lost { entity: 1_048_582 },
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
                        dirt: Some(0.5),
                        plate: Some("12ABC345".into()),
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
                        plate: None,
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
        ToServer::Check {
            runtime: "Stand-in 1.0".into(),
            build: "0123456789ab".into(),
            findings: vec!["loader:fps.dll".into()],
        },
        ToServer::Ended {
            reason: "native fault".into(),
            resource: Some("hud".into()),
            native: Some("GET_ENTITY_COORDS".into()),
        },
        ToServer::Model(romevi_session::model::Facts {
            model: 0x0123_4567_89AB_CDEF,
            size: Some([[-1.0, -2.5, -0.5], [1.0, 2.5, 1.0]]),
            bones: vec![
                romevi_session::model::Bone("chassis".into(), -1, [0.0; 3], [0.0; 3]),
                romevi_session::model::Bone("boot".into(), 0, [0.0, -2.0, 0.5], [0.0, 0.0, 90.0]),
            ],
        }),
        ToServer::UiUsed {
            id: 1,
            at: Some([1.0, 2.0, 3.0]),
            option: None,
        },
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
            pause: gameui::pause::Support {
                pages: true,
                entries: false,
                game_entries: true,
                open: false,
            },
        }),
        ToServer::UiPauseSelected {
            page: 4,
            serial: 9,
            row: 0,
        },
        ToServer::UiPauseChanged {
            page: 4,
            serial: 9,
            row: 1,
            value: 10,
        },
        ToServer::UiPauseOpened { page: 4, serial: 9 },
        ToServer::UiSwitcherSupport { shows: true },
        ToServer::UiSwitcherOpened,
        ToServer::UiSwitcherClosed {
            reason: gameui::switcher::Left::Chosen,
            key: Some(3),
        },
        ToServer::UiPauseClosed {
            page: 4,
            reason: gameui::Closed::Back,
        },
        ToServer::SkySupport { camera: true },
        ToServer::SkyTold(romevi_session::sky::Told {
            serial: 6,
            screen: false,
            camera: romevi_session::sky::Stage::Rising,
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
        ToServer::PhoneAppsSupport { shows: true },
        ToServer::ConsoleSupport { shows: true },
        ToServer::ConsoleSignIn {
            ask: "9f".into(),
            password: romevi_session::console::Typed::new("typed".into()),
        },
        ToServer::PhoneAct(romevi_session::phone::apps::Done {
            app: 4,
            serial: 9,
            act: romevi_session::phone::apps::Act::Row(12),
        }),
        ToServer::LookMade {
            token: 7,
            made: true,
            missing: vec![0x9656_D27C],
            heightless: true,
        },
        ToServer::AssetsState(romevi_session::assets::state::Report {
            state: romevi_session::assets::state::State::Downloading,
            bytes: 1_048_576,
            total: 4_194_304,
            failure: None,
        }),
        ToServer::Sit {
            sit: Some(romevi_session::sit::Sit {
                scenario: 0,
                at: [1.5, -2.0, 30.25],
                heading: 270.0,
            }),
        },
        ToServer::AmmoType {
            weapon: 0x6370_1876,
            ammo: 0x0BAD_CAFE,
        },
        ToServer::AmmoGained {
            ammo: 0x0BAD_CAFE,
            rounds: 24,
        },
        ToServer::AmmoReport {
            ammo: 0x0BAD_CAFE,
            rounds: 0,
        },
        ToServer::MoneyMoved {
            cash: -250,
            bank: 250,
        },
        ToServer::PhotoPart(romevi_session::photo::Part {
            id: 7,
            index: 0,
            count: 1,
            width: 640,
            height: 360,
            png: "iVBORw0KGgo=".into(),
            placed: false,
        }),
        ToServer::PhotoFailed(romevi_session::photo::Failed {
            id: 8,
            why: "the game draws in HDR".into(),
        }),
        ToServer::RecordStarted {
            id: 4,
            silent: Some("no encoder".to_owned()),
        },
        ToServer::RecordRefused {
            id: 5,
            why: "the player did not allow it".into(),
        },
        ToServer::RecordEnded {
            id: 4,
            end: romevi_session::record::End::Player,
        },
        ToServer::VoiceRecordable { on: true },
        ToServer::MapObject(romevi_session::map_object::MapObject {
            model: 0xF00D_0000_0000_BEEF,
            position: [12.5, -40.25, 30.0],
            state: romevi_session::map_object::map_object_state::LOOTED,
        }),
        ToServer::GuardNote {
            data: "AQID".into(),
        },
        ToServer::ScriptEffect {
            resource: "hud".into(),
            effects: 3,
        },
        ToServer::ScreenUsed {
            resource: "bank".into(),
            model: 0x1111_2222_3333_4444,
            position: [10.0, 20.0, 30.0],
            on: true,
        },
        ToServer::EventReport(EventReport::Support { supported: true }),
        ToServer::EventReport(EventReport::Started {
            reference: 3,
            program: 1_920_960_125,
            entry: 1_342_418_883,
        }),
        ToServer::EventReport(EventReport::Ended { reference: 3 }),
        ToServer::EventReport(EventReport::Share {
            event: 12,
            entities: vec![Ambient {
                reference: 4,
                kind: Kind::Object.code(),
                model: 0xBA6,
                position: [1.5, 2.0, 3.0],
                rotation: [0.0; 3],
                velocity: [0.0; 3],
                engine: 0.0,
                body: 0.0,
                flags: 0,
                seat: None,
                appearance: Appearance::default(),
            }],
            claims: vec![77],
        }),
        ToServer::EventReport(EventReport::Seats {
            event: 12,
            seats: vec![(78, 79, DRIVER), (80, 0, DRIVER)],
        }),
    ]
}

/// The name a report of a street event is pinned by.
pub(crate) fn event_report_name(report: &EventReport) -> &'static str {
    match report {
        EventReport::Support { .. } => "event_report_support",
        EventReport::Started { .. } => "event_report_started",
        EventReport::Ended { .. } => "event_report_ended",
        EventReport::Share { .. } => "event_report_share",
        EventReport::Seats { .. } => "event_report_seats",
    }
}

pub(crate) fn to_server_name(packet: &ToServer) -> &'static str {
    match packet {
        ToServer::NuiCallback { .. } => "nui_callback",
        ToServer::NuiReleased { .. } => "nui_released",
        ToServer::NativeResult { .. } => "native_result",
        ToServer::Done { .. } => "done",
        ToServer::Failed { .. } => "failed",
        ToServer::Report { .. } => "report",
        ToServer::Shot { .. } => "shot",
        ToServer::Aim { .. } => "aim",
        ToServer::Propose { .. } => "propose",
        ToServer::Seat { .. } => "seat",
        ToServer::Leave { .. } => "leave",
        ToServer::Radio { .. } => "radio",
        ToServer::Dirt { .. } => "dirt",
        ToServer::Plate { .. } => "plate",
        ToServer::Condition { .. } => "condition",
        ToServer::Alarm { .. } => "alarm",
        ToServer::Repaired { .. } => "repaired",
        ToServer::FilledUp { .. } => "filled_up",
        ToServer::Fuel { .. } => "fuel",
        ToServer::TaskEnded { .. } => "task_ended",
        ToServer::RideSeat { .. } => "ride_seat",
        ToServer::PedSupport(_) => "ped_support",
        ToServer::Fitted(_) => "vehicle_parts",
        ToServer::FittedSupport => "vehicle_parts_support",
        ToServer::Take { .. } => "take",
        ToServer::Street { .. } => "street",
        ToServer::Appearance { .. } => "appearance",
        ToServer::Lost { .. } => "lost",
        ToServer::Explosion(_) => "explosion",
        ToServer::Projectile(_) => "projectile",
        ToServer::Fire(_) => "fire",
        ToServer::Burning { .. } => "burning",
        ToServer::Hooks { .. } => "hooks",
        ToServer::Check { .. } => "check",
        ToServer::Ended { .. } => "ended",
        ToServer::Model(_) => "model_facts",
        ToServer::UiUsed { .. } => "ui_used",
        ToServer::UiMenuSelected { .. } => "ui_menu_selected",
        ToServer::UiMenuHighlighted { .. } => "ui_menu_highlighted",
        ToServer::UiMenuClosed { .. } => "ui_menu_closed",
        ToServer::UiDialogAnswer { .. } => "ui_dialog_answer",
        ToServer::UiSupport(_) => "ui_support",
        ToServer::UiPauseSelected { .. } => "ui_pause_selected",
        ToServer::UiPauseChanged { .. } => "ui_pause_changed",
        ToServer::UiPauseOpened { .. } => "ui_pause_opened",
        ToServer::UiPauseClosed { .. } => "ui_pause_closed",
        ToServer::UiSwitcherSupport { .. } => "ui_switcher_support",
        ToServer::UiSwitcherOpened => "ui_switcher_opened",
        ToServer::UiSwitcherClosed { .. } => "ui_switcher_closed",
        ToServer::PhoneAppsSupport { .. } => "phone_apps_support",
        ToServer::PhoneAct(_) => "phone_act",
        ToServer::SkySupport { .. } => "sky_support",
        ToServer::ConsoleSupport { .. } => "console_support",
        ToServer::ConsoleSignIn { .. } => "console_sign_in",
        ToServer::SkyTold(_) => "sky_told",
        ToServer::Spawned(_) => "spawned",
        ToServer::PhoneSupport(_) => "phone_support",
        ToServer::PhoneState { .. } => "phone_state",
        ToServer::PhoneEvent(_) => "phone_event",
        ToServer::LookMade { .. } => "look_made",
        ToServer::AssetsState(_) => "assets_state",
        ToServer::Sit { .. } => "sit",
        ToServer::MoneyMoved { .. } => "money_moved",
        ToServer::AmmoType { .. } => "ammo_type",
        ToServer::AmmoGained { .. } => "ammo_gained",
        ToServer::AmmoReport { .. } => "ammo_report",
        ToServer::PhotoPart(_) => "photo_part",
        ToServer::PhotoFailed(_) => "photo_failed",
        ToServer::RecordStarted { .. } => "record_started",
        ToServer::RecordRefused { .. } => "record_refused",
        ToServer::RecordEnded { .. } => "record_ended",
        ToServer::VoiceRecordable { .. } => "voice_recordable",
        ToServer::MapObject(_) => "map_object",
        ToServer::GuardNote { .. } => "guard_note",
        ToServer::ScriptEffect { .. } => "script_effect",
        ToServer::ScreenUsed { .. } => "screen_used",
        ToServer::EventReport(report) => event_report_name(report),
    }
}
