// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The packets of the pause menu's pages and the character switcher.

use romevi_session::packet::ToClient;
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
        },
        ToClient::UiSwitcherShow { open: true },
        ToClient::UiSwitcherPicture(phone::Picture {
            name: "a1b2".into(),
            png: "iVBORw==".into(),
        }),
    ]
}
