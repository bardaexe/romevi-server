// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The packets of the pause menu's pages, the character switcher and the phone's own apps.

use romevi_session::packet::ToClient;
use romevi_session::phone::apps;
use romevi_session::{gameui, phone};

/// One of each packet to the game.
pub fn screens() -> Vec<ToClient> {
    vec![
        ToClient::UiPauseEntries {
            entries: vec![gameui::pause::Entry {
                id: 3,
                label: "Garage".into(),
                pages: vec![4, 5],
                in_settings: true,
            }],
            game: vec![gameui::pause::GameEntry {
                name: "store".into(),
                hidden: false,
                label: Some("Shop".into()),
            }],
        },
        ToClient::UiPausePage(gameui::pause::Page {
            page: 4,
            serial: 9,
            title: "Garage".into(),
            description: "Your cars".into(),
            back: "Back".into(),
            sections: vec![gameui::pause::Section {
                title: "My car".into(),
                rows: vec![
                    gameui::pause::Row {
                        kind: gameui::pause::RowKind::Action,
                        label: "Bring my car".into(),
                        description: "Costs $50.".into(),
                        disabled: true,
                        ..Default::default()
                    },
                    gameui::pause::Row {
                        kind: gameui::pause::RowKind::Choice,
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
        ToClient::UiSwitcher {
            entries: vec![gameui::switcher::Entry {
                key: 3,
                name: "Maya".into(),
                line: "Level 12".into(),
                look: Some(romevi_session::Look::new(0x1234, vec![5, 6])),
                picture: Some("a1b2".into()),
                locked: Some("In prison".into()),
                current: true,
            }],
            more: true,
        },
        ToClient::UiSwitcherOptions(gameui::switcher::Options {
            name: true,
            line: true,
            counter: true,
            slots: std::num::NonZeroU16::new(4),
        }),
        ToClient::UiSwitcherSelect { key: 3 },
        ToClient::UiSwitcherShow { open: true },
        ToClient::UiSwitcherPicture(phone::Picture {
            name: "a1b2".into(),
            png: "iVBORw==".into(),
        }),
        ToClient::PhoneApps {
            apps: vec![
                apps::Shown {
                    app: 4,
                    content: apps::Content::List,
                },
                apps::Shown {
                    app: 5,
                    content: apps::Content::Page {
                        resource: "bank".into(),
                        page: "phone/index.html".into(),
                        sideways: true,
                        keyboard: false,
                        cursor: true,
                    },
                },
            ],
        },
        ToClient::PhoneView(apps::View {
            app: 4,
            serial: 9,
            title: "Garage".into(),
            back: true,
            tabs: vec!["Mine".into(), "Shared".into()],
            tab: 1,
            rows: vec![apps::Row {
                key: 12,
                kind: apps::RowKind::Choice,
                label: "Sedan".into(),
                text: "In the garage".into(),
                note: "12:30".into(),
                picture: Some(apps::RowPicture::File {
                    resource: "garage".into(),
                    path: "phone/car.png".into(),
                }),
                button: "Bring".into(),
                dot: true,
                disabled: true,
            }],
            input: Some(apps::Input {
                hint: "Search".into(),
                button: "Go".into(),
            }),
            empty: "No cars".into(),
        }),
        ToClient::PhoneApp {
            tell: apps::Tell::Message {
                app: 5,
                data: serde_json::json!({"balance": 12}),
            },
        },
        ToClient::PhoneOwner(apps::Owner {
            name: "Maya".into(),
            picture: Some("bank.maya".into()),
        }),
    ]
}
