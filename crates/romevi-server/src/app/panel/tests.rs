// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The panel's live orders on a server without players.
use std::sync::Arc;

use serde_json::{Value, json};

use super::parts::Parts;
use super::{backups, players, resources};
use crate::panel::order::{By, Order};
use crate::{Server, ServerOptions};

fn server() -> Server {
    Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

fn order(kind: &str, args: Value) -> Order {
    Order {
        id: "1".into(),
        kind: kind.into(),
        args,
        by: By {
            account: "ana".into(),
            name: "Ana".into(),
            owner: true,
            rights: Vec::new(),
        },
    }
}

#[test]
fn a_part_that_is_not_there_says_so_and_makes_nothing_up() {
    let server = server();
    let parts = Parts::default();
    assert!(parts.names().is_empty());
    let asked = backups::answer(&parts, &order("backups.list", json!({})));
    assert_eq!(asked.unwrap_err().code, "unavailable");
    let status = order("profiler.status", json!({}));
    let asked = resources::answer(&server.shared, &parts, &status);
    assert_eq!(asked.unwrap_err().code, "unavailable");
    let list = order("resources.list", json!({}));
    let listed = resources::answer(&server.shared, &parts, &list).unwrap();
    assert_eq!(listed, json!({ "resources": [], "figures": null }));
}

#[test]
fn a_resource_order_takes_no_other_console_line() {
    let server = server();
    let run = |action: &str, name: &str| {
        let order = order("resources.run", json!({ "action": action, "name": name }));
        resources::answer(&server.shared, &Parts::default(), &order)
            .unwrap_err()
            .code
    };
    assert_eq!(run("quit", "chat"), "bad_order");
    assert_eq!(run("start", "chat; quit"), "missing");
}

#[test]
fn an_order_about_someone_who_left_does_nothing() {
    let server = server();
    let hub = Arc::clone(&server.shared);
    let said = |kind: &str, args: Value| players::answer(&hub, &order(kind, args));
    assert_eq!(
        said("players.list", json!({})).unwrap(),
        json!({ "players": [] })
    );
    let kick = said("players.kick", json!({ "player": 7, "reason": "spam" }));
    assert_eq!(kick.unwrap_err().code, "missing");
    let long = said("players.ban", json!({ "player": 7, "seconds": u64::MAX }));
    assert!(long.is_err());
}
