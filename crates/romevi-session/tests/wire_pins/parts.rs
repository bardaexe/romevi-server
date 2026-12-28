// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the pinned packets are made of: an in-game function, a menu's row, and the wish for the
//! loading screen and the camera over the sky.

use romevi_session::gameui;
use romevi_session::packet::{Function, ToClient};
use romevi_session::sky::{Camera, Over, Wish};

/// What the server wishes of a player's loading screen and camera over the sky.
pub fn sky() -> ToClient {
    ToClient::Sky(Wish {
        serial: 6,
        screen: Some(false),
        text: Some("Choosing".into()),
        camera: Camera::Up(Over {
            at: Some([10.0, 20.0, 5.5]),
            height: 400.0,
            angle: 60.0,
            heading: 90.0,
            ms: 4000,
        }),
    })
}

pub fn function() -> Function {
    let source = "function(x) return x + 1 end".to_owned();
    Function {
        hash: Function::hash_of("hud/server.lua", 12, &source),
        source,
        file: "hud/server.lua".into(),
        line: 12,
        names: vec!["AddOne".into()],
    }
}

pub fn row(label: &str) -> gameui::Row {
    gameui::Row {
        label: label.into(),
        description: "Hot".into(),
        price: "$3".into(),
        category: "Drinks".into(),
        disabled: false,
    }
}
