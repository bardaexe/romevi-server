// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The panel's live orders on a server without players.
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::parts::{Console, Parts, Ran};
use super::{backups, players, resources};
use crate::panel::order::{By, Order};
use crate::store::backups::Places;
use crate::store::database::Options;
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

/// A console nobody asks.
struct Silent;

impl Console for Silent {
    fn run(&self, _who: &str, _line: &str) -> Ran {
        Ran {
            ok: false,
            lines: Vec::new(),
        }
    }
}

#[test]
fn the_panel_reads_the_profiler_and_hears_why_it_does_not_start() {
    let server = server();
    let parts = Parts::of(&server.shared, Box::new(Silent));
    let ask =
        |kind: &str, args: Value| resources::answer(&server.shared, &parts, &order(kind, args));
    let listed = ask("resources.list", json!({})).unwrap();
    assert_eq!(listed["figures"]["resources"], json!([]));
    let status = ask("profiler.status", json!({})).unwrap();
    assert_eq!(status["running"], json!(false));
    assert_eq!(status["summary"], json!([]));
    for (kind, args) in [
        ("profiler.start", json!({ "seconds": 0 })),
        ("profiler.start", json!({ "seconds": 5 })),
        ("profiler.stop", json!({})),
    ] {
        // No length of a recording, and a server that runs no resources.
        assert_eq!(ask(kind, args).unwrap_err().code, "failed");
    }
}

#[test]
fn a_recording_is_read_from_the_folder_it_is_written_to() {
    assert_eq!(
        crate::panel::pieces::RECORDINGS,
        crate::app::profiling::FOLDER
    );
}

/// How long a backup of an empty server may take to be made or read.
const SOON: Duration = Duration::from_secs(20);

#[test]
fn the_panel_makes_a_backup_and_has_the_next_start_put_it_back() {
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).unwrap();
    let name = format!("romevi-panel-backups-{:x}", u64::from_le_bytes(random));
    let folder = std::env::temp_dir().join(name);
    let db = folder.join("db");
    std::fs::create_dir_all(&db).unwrap();
    let places = Places {
        profiles: db.join("profiles.redb"),
        world: db.join("world.sqlite"),
        scripts: db.join("framework.sqlite"),
        files: db.join("files"),
    };
    let database = Options::sqlite(&places.scripts);
    let server = server();
    server
        .set_backups(folder.join("backups"), places, database)
        .unwrap();
    let parts = Parts::of(&server.shared, Box::new(Silent));
    assert_eq!(parts.names(), ["console", "backups", "figures"]);
    let ask = |kind: &str, args: Value| backups::answer(&parts, &order(kind, args));
    let until = |there: &dyn Fn(&Value) -> bool| {
        let begun = Instant::now();
        loop {
            let listed = ask("backups.list", json!({})).unwrap();
            if there(&listed) {
                return listed;
            }
            assert!(begun.elapsed() < SOON, "{listed}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };

    ask("backups.make", json!({ "note": "before the garage" })).unwrap();
    let listed = until(&|listed| listed["state"]["last"].is_object());
    assert_eq!(listed["state"]["last"]["error"], Value::Null, "{listed}");
    let backup = &listed["backups"][0];
    assert_eq!(backup["kind"], "manual");
    assert_eq!(backup["note"], "before the garage");
    let named = json!({ "name": backup["name"] });

    // It is read first; only then is it noted for the next start.
    ask("backups.restore", named.clone()).unwrap();
    let listed = until(&|listed| listed["state"]["read"].is_object());
    assert_eq!(listed["state"]["read"]["error"], Value::Null, "{listed}");
    assert_eq!(listed["state"]["restore"], named["name"]);
    assert_eq!(
        ask("backups.remove", named.clone()).unwrap_err().code,
        "failed"
    );
    assert_eq!(
        ask("backups.cancel", json!({})).unwrap(),
        json!({ "was": true })
    );
    ask("backups.remove", named.clone()).unwrap();

    let elsewhere = json!({ "name": "../db/world", "at": 0 });
    for (kind, args) in [
        ("backups.restore", &named),
        ("backups.remove", &named),
        ("backups.remove", &elsewhere),
        ("backups.read", &elsewhere),
    ] {
        let refused = ask(kind, args.clone()).unwrap_err();
        assert_eq!(refused.code, "missing", "{kind}");
    }
    drop(parts);
    drop(server);
    let _ = std::fs::remove_dir_all(&folder);
}
