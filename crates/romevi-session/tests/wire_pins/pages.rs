// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages' samples the wire pins hold (`page.<name>`): not on the wire, what the in-game
//! runtime hands the framework, as JSON.

use romevi_session::{nui::dui, packet::Page};
use serde_json::json;

/// Each variant's name; a new variant does not compile until it is named (and pinned) here.
pub(crate) fn page_name(page: &Page) -> &'static str {
    match page {
        Page::Message { .. } => "message",
        Page::Focus { .. } => "focus",
        Page::Reply { .. } => "reply",
        Page::Callback { .. } => "callback",
        Page::CallbackEnd { .. } => "callback_end",
        Page::Release { .. } => "release",
        Page::DuiCreate { .. } => "dui_create",
        Page::DuiSurface { .. } => "dui_surface",
        Page::DuiMessage { .. } => "dui_message",
        Page::DuiDelete { .. } => "dui_delete",
        Page::DuiPhone { .. } => "dui_phone",
        Page::DuiPhoneApp { .. } => "dui_phone_app",
        Page::DuiPhoneOpen { .. } => "dui_phone_open",
        Page::DuiModelScreen { .. } => "dui_model_screen",
        Page::DuiFocus { .. } => "dui_focus",
    }
}

/// One of each page message.
pub(crate) fn pages() -> Vec<Page> {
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
        Page::DuiPhone { id: 3, on: true },
        Page::DuiPhoneApp {
            id: 3,
            app: Some("camera".into()),
        },
        Page::DuiPhoneOpen { id: 3 },
        Page::DuiModelScreen {
            id: 3,
            models: vec![0x1111_2222_3333_4444],
            index: Some(0),
            used: true,
            hold: vec![0x4CF8_71D0],
        },
        Page::DuiFocus {
            id: 3,
            focus: true,
            cursor: true,
        },
    ]
}
