// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use serde_json::json;

#[test]
fn packets_round_trip_in_both_directions() {
    for packet in [
        ToClient::NuiMessage {
            resource: "hud".into(),
            data: json!({"action": "open", "items": [1, 2, 3]}),
        },
        ToClient::NuiFocus {
            resource: "hud".into(),
            focus: true,
            cursor: false,
        },
        ToClient::NuiReply {
            id: 7,
            status: 200,
            body: json!("ok"),
        },
        ToClient::Native {
            id: 3,
            name: "SET_PED_ARMOUR".into(),
            args: vec![json!(1), json!(100)],
            resource: Some("hud".into()),
        },
        ToClient::Native {
            id: 0,
            name: "SET_PED_ARMOUR".into(),
            args: vec![],
            resource: None,
        },
        ToClient::Define {
            resource: "hud".into(),
            function: Function {
                hash: Function::hash_of("hud/server.lua", 3, "function() end"),
                source: "function() end".into(),
                file: "hud/server.lua".into(),
                line: 3,
                names: vec!["Draw".into()],
            },
            compatible: true,
        },
        ToClient::Forget {
            resource: "hud".into(),
        },
        ToClient::Run {
            resource: "hud".into(),
            task: 9,
            function: "romevi:preload".into(),
            args: vec![json!({"models": [1]})],
        },
        ToClient::Send {
            resource: "hud".into(),
            task: 9,
            data: json!({"health": 50}),
        },
        ToClient::Cancel {
            resource: "hud".into(),
            task: 9,
        },
        ToClient::UiInteractions {
            set: vec![crate::gameui::Interaction {
                id: 4,
                target: crate::gameui::Target::Entity {
                    id: 1 << 20,
                    offset: [0.0, 0.0, 0.5],
                },
                label: "Buy a coffee".into(),
                hold: 600,
                radius: 1.5,
                facing: true,
                on_foot: false,
            }],
            remove: vec![2, 3],
            options: vec![crate::gameui::Offers {
                of: 4,
                title: Some("The counter".into()),
                options: vec![offer(1, false), offer(2, true)],
            }],
        },
        ToClient::UiMenu(crate::gameui::Menu {
            serial: 7,
            title: "Bean Machine".into(),
            rows: vec![
                crate::gameui::Row {
                    label: "Espresso".into(),
                    description: "Small and strong.".into(),
                    price: "$4".into(),
                    ..Default::default()
                },
                crate::gameui::Row {
                    label: "Beans".into(),
                    category: "To take home".into(),
                    disabled: true,
                    ..Default::default()
                },
            ],
            highlight: 1,
            at: Some([1.0, 2.0, 3.0]),
        }),
        ToClient::UiMenuRows {
            serial: 8,
            before: 7,
            rows: vec![],
        },
        ToClient::UiMenuClose { serial: 8 },
        ToClient::UiDialog {
            id: 2,
            title: "Garage".into(),
            text: "Sell it?".into(),
            choices: vec!["Yes".into(), "No".into()],
        },
        ToClient::UiDialogClose { id: 2 },
        ToClient::UiNotice {
            kind: "card".into(),
            title: "Garage".into(),
            text: "Sold.".into(),
            ms: Some(4000),
        },
        ToClient::UiNoticeClear { kind: None },
        ToClient::UiObjective {
            text: Some("Find the car".into()),
        },
        ToClient::UiPauseEntries {
            entries: vec![crate::gameui::pause::Entry {
                id: 3,
                label: "Garage".into(),
                pages: vec![4, 5],
                in_settings: true,
            }],
            game: vec![crate::gameui::pause::GameEntry {
                name: "store".into(),
                hidden: false,
                label: Some("Shop".into()),
            }],
        },
        ToClient::UiPausePage(crate::gameui::pause::Page {
            page: 4,
            serial: 9,
            title: "Garage".into(),
            description: "Your cars".into(),
            back: "Back".into(),
            sections: vec![crate::gameui::pause::Section {
                title: "My car".into(),
                rows: vec![
                    crate::gameui::pause::Row {
                        kind: crate::gameui::pause::RowKind::Action,
                        label: "Bring my car".into(),
                        description: "Costs $50.".into(),
                        disabled: true,
                        ..Default::default()
                    },
                    crate::gameui::pause::Row {
                        kind: crate::gameui::pause::RowKind::Choice,
                        label: "Colour".into(),
                        value: 2,
                        choices: vec!["Red".into(), "Blue".into()],
                        ..Default::default()
                    },
                ],
            }],
            tab: Some(5),
        }),
        ToClient::UiPauseForget { page: 4 },
        ToClient::UiPauseOpen { page: 4, serial: 9 },
        ToClient::UiPauseClose { page: 4 },
    ] {
        assert_eq!(ToClient::decode(&packet.encode().unwrap()).unwrap(), packet);
    }
    for packet in [
        ToServer::NuiCallback {
            resource: "hud".into(),
            name: "close".into(),
            id: 7,
            body: json!({"x": 1}),
        },
        ToServer::NativeResult {
            id: 3,
            error: None,
            results: vec![json!(100)],
        },
        ToServer::NativeResult {
            id: 4,
            error: Some("unknown native".into()),
            results: vec![],
        },
        ToServer::Done {
            task: 9,
            results: vec![json!(true)],
        },
        ToServer::Failed {
            task: 9,
            error: "hud/server.lua:4: boom".into(),
        },
        ToServer::Report {
            task: 9,
            data: json!({"key": "E"}),
        },
        ToServer::Ended {
            reason: "out of native memory".into(),
            resource: Some("hud".into()),
            native: Some("SET_PED_ARMOUR".into()),
        },
        ToServer::Propose {
            reference: 3,
            model: 0x1234_5678_9ABC_DEF0,
            position: [1.0, 2.0, 3.0],
            rotation: [0.0, 0.0, 90.0],
            velocity: [0.0; 3],
            engine: 1000.0,
            body: 990.0,
            flags: 1,
            seat: -1,
        },
        ToServer::Seat {
            entity: 1 << 20,
            seat: 0,
        },
        ToServer::Leave { entity: 1 << 20 },
        ToServer::Radio {
            entity: 1 << 20,
            station: crate::radio::OFF,
        },
        ToServer::Dirt {
            entity: 1 << 20,
            dirt: 0.25,
        },
        ToServer::Plate {
            entity: 1 << 20,
            plate: "ROME VI".into(),
        },
        ToServer::Condition {
            entity: 1 << 20,
            doors: 0b10,
            tyres: 0b1001,
            windows: 0x801,
            repairs: 3,
        },
        ToServer::Alarm {
            entity: 1 << 20,
            on: true,
        },
        ToServer::FilledUp {
            entity: 1 << 20,
            level: 1.0,
        },
        ToServer::Repaired { entity: 1 << 20 },
        ToServer::Fuel {
            entity: 1 << 20,
            level: 0.25,
            litres: 50,
        },
        ToServer::TaskEnded {
            entity: 1 << 20,
            number: 3,
        },
        ToServer::RideSeat {
            entity: 1 << 20,
            vehicle: (1 << 20) + 1,
            seat: 0,
        },
        ToServer::PedSupport(crate::entity::PedSupport { knock_down: true }),
        ToServer::Fitted(crate::vehicle_parts::FittedReading {
            entity: 1 << 20,
            revision: 2,
            parts: crate::vehicle_parts::PartList(vec![5, 6]),
            liveries: [6, 0],
        }),
        ToServer::FittedSupport,
        ToServer::Take { entity: 1 << 20 },
        ToServer::Lost { entity: 1 << 20 },
        ToServer::Street {
            entities: vec![
                Ambient {
                    reference: 1,
                    kind: 1,
                    model: 0xC0FFEE,
                    position: [1.0, 2.0, 3.0],
                    rotation: [0.0, 0.0, 45.0],
                    velocity: [5.0, 0.0, 0.0],
                    engine: 1000.0,
                    body: 1000.0,
                    flags: 1,
                    seat: None,
                    appearance: Appearance {
                        outfit: 0,
                        dirt: Some(0.5),
                        plate: Some("12ABC345".into()),
                    },
                },
                Ambient {
                    reference: 2,
                    kind: 2,
                    model: 0xBEEF,
                    position: [1.0, 2.0, 3.0],
                    rotation: [0.0; 3],
                    velocity: [0.0; 3],
                    engine: 200.0,
                    body: 0.0,
                    flags: 0,
                    seat: Some((1, -1)),
                    appearance: Appearance {
                        outfit: 0x1234,
                        dirt: None,
                        plate: None,
                    },
                },
            ],
        },
        ToServer::Appearance {
            entities: vec![1 << 20, (1 << 20) + 1],
        },
        ToServer::Shot {
            seen: 5,
            weapon: 7,
            origin: [0.0; 3],
            direction: [1.0, 0.0, 0.0],
            hit: Some(Hit {
                target: 3,
                point: [4.0, 0.0, 0.0],
                bone: 0,
            }),
            shooter: Some(1 << 20),
            pull: 0,
        },
        ToServer::Aim { target: Some(3) },
        ToServer::Aim { target: None },
        ToServer::Burning { burning: true },
        ToServer::Hooks { on: false },
        ToServer::Check {
            runtime: "Stand-in 1.0".into(),
            build: "0123456789ab".into(),
            findings: vec!["loader:fps.dll".into()],
        },
        ToServer::NuiReleased {
            resource: "hud".into(),
        },
        ToServer::Model(crate::model::Facts {
            model: 0x0123_4567_89AB_CDEF,
            size: Some([[-1.0, -2.5, -0.5], [1.0, 2.5, 1.0]]),
            bones: vec![
                crate::model::Bone("chassis".into(), -1, [0.0; 3], [0.0; 3]),
                crate::model::Bone("boot".into(), 0, [0.0, -2.0, 0.5], [0.0, 0.0, 90.0]),
            ],
        }),
        ToServer::UiUsed {
            id: 4,
            at: None,
            option: None,
        },
        ToServer::UiUsed {
            id: 4,
            at: Some([1.0, 2.0, 3.5]),
            option: Some(2),
        },
        ToServer::UiMenuSelected { serial: 7, row: 0 },
        ToServer::UiMenuHighlighted { serial: 7, row: 1 },
        ToServer::UiMenuClosed {
            serial: 7,
            reason: crate::gameui::Closed::Back,
        },
        ToServer::UiDialogAnswer {
            id: 2,
            choice: Some(1),
        },
        ToServer::UiDialogAnswer {
            id: 2,
            choice: None,
        },
        ToServer::UiSupport(crate::gameui::Support::ALL),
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
        ToServer::UiPauseClosed {
            page: 4,
            reason: crate::gameui::Closed::Back,
        },
        ToServer::AssetsState(crate::assets::state::Report {
            state: crate::assets::state::State::Downloading,
            bytes: 312,
            total: 840,
            failure: None,
        }),
        ToServer::Sit {
            sit: Some(crate::sit::Sit {
                scenario: 0x0BAD_CAFE,
                at: [1.0, 2.0, 3.0],
                heading: 45.0,
            }),
        },
        ToServer::Sit { sit: None },
        ToServer::MapObject(crate::map_object::MapObject {
            model: 0xF00D_0000_0000_BEEF,
            position: [12.5, -40.25, 30.0],
            state: crate::map_object::map_object_state::LOOTED,
        }),
    ] {
        assert_eq!(ToServer::decode(&packet.encode().unwrap()).unwrap(), packet);
    }
    assert_eq!(
        String::from_utf8(
            ToClient::NuiFocus {
                resource: "hud".into(),
                focus: true,
                cursor: true
            }
            .encode()
            .unwrap()
        )
        .unwrap(),
        r#"{"t":"nui.focus","resource":"hud","focus":true,"cursor":true}"#
    );
}

#[test]
fn oversized_and_unknown_packets_are_refused() {
    let big = ToClient::NuiMessage {
        resource: "hud".into(),
        data: json!("x".repeat(MAX_PACKET)),
    };
    assert!(big.encode().is_err());
    assert!(ToClient::decode(br#"{"t":"format.disk"}"#).is_err());
    // A server that names no resource is understood all the same.
    assert!(matches!(
        ToClient::decode(br#"{"t":"native","id":1,"name":"0x1","args":[]}"#),
        Ok(ToClient::Native { resource: None, .. })
    ));
    assert!(ToServer::decode(b"").is_err());
    assert!(ToServer::decode(&vec![b' '; MAX_PACKET + 1]).is_err());
}

/// An option, plain or with everything it can have.
fn offer(key: u32, full: bool) -> crate::gameui::Offer {
    crate::gameui::Offer {
        key,
        label: "Buy a coffee".into(),
        description: if full {
            "Sold out".into()
        } else {
            String::new()
        },
        hold: if full { 600 } else { 0 },
        radius: 1.5,
        on_foot: !full,
        greyed: full,
    }
}

/// What a game and a server from before the options were sent read (mod 1.0.0, server build 14).
#[derive(serde::Deserialize)]
#[serde(tag = "t")]
enum Older {
    #[serde(rename = "ui.interactions")]
    Interactions {
        #[serde(default)]
        set: Vec<crate::gameui::Interaction>,
        #[serde(default)]
        remove: Vec<u32>,
    },
    #[serde(rename = "ui.used")]
    Used {
        id: u32,
        #[serde(default)]
        at: Option<[f32; 3]>,
    },
}

#[test]
fn an_older_game_reads_the_one_prompt_and_an_older_server_the_use() {
    let item = crate::gameui::Interaction {
        id: 4,
        target: crate::gameui::Target::Position([1.0, 2.0, 3.0]),
        label: "Interact".into(),
        hold: 0,
        radius: 1.5,
        facing: true,
        on_foot: true,
    };
    let packet = ToClient::UiInteractions {
        set: vec![item.clone()],
        remove: vec![9],
        options: vec![crate::gameui::Offers {
            of: 4,
            title: None,
            options: vec![offer(1, false), offer(2, true)],
        }],
    };
    let older: Older = serde_json::from_slice(&packet.encode().unwrap()).unwrap();
    assert!(matches!(older, Older::Interactions { set, remove } if set == [item] && remove == [9]));
    let used = ToServer::UiUsed {
        id: 4,
        at: None,
        option: Some(2),
    };
    let older: Older = serde_json::from_slice(&used.encode().unwrap()).unwrap();
    assert!(matches!(older, Older::Used { id: 4, at: None }));
}

#[test]
fn packets_of_an_older_server_and_game_have_no_options() {
    let packet = ToClient::decode(br#"{"t":"ui.interactions","set":[],"remove":[2]}"#).unwrap();
    assert_eq!(
        packet,
        ToClient::UiInteractions {
            set: Vec::new(),
            remove: vec![2],
            options: Vec::new(),
        }
    );
    let used = ToServer::decode(br#"{"t":"ui.used","id":4}"#).unwrap();
    let plain = ToServer::UiUsed {
        id: 4,
        at: None,
        option: None,
    };
    assert_eq!(used, plain);
    assert_eq!(plain.encode().unwrap(), br#"{"t":"ui.used","id":4}"#);
}

#[test]
fn a_games_ped_support_reads_with_its_default() {
    use crate::entity::PedSupport;
    let able = ToServer::PedSupport(PedSupport { knock_down: true });
    assert_eq!(
        String::from_utf8(able.encode().unwrap()).unwrap(),
        r#"{"t":"ped.support","knockDown":true}"#
    );
    assert_eq!(
        ToServer::decode(br#"{"t":"ped.support"}"#).unwrap(),
        ToServer::PedSupport(PedSupport::default())
    );
}
