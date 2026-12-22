// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Every example resource the package ships (`examples/resources/[examples]`) starts in the
//! resource host, all at once and with a server's world, without an error; a player joins and
//! leaves them, and they stop cleanly. Each is written in the scripting API only: its manifest
//! lists `scripts`, and its page talks through the page's `Nui` object.
use super::host::Host;
use romevi_script::ScriptPlayer;
use std::path::{Path, PathBuf};

fn examples() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/resources")
}

/// The example resources, by name.
fn names(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root.join("[examples]"))
        .unwrap()
        .flatten()
        .filter(|entry| {
            let manifest = romevi_script::manifest::find(|name| entry.path().join(name).is_file());
            manifest.expect("one manifest").is_some()
        })
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Every file of a folder, recursively.
fn files(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push(path);
        }
    }
    found
}

fn player(id: u64) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: format!("p{id}"),
        identifier: Some(format!("romevi:{id}")),
        coords: Some([-990.0, -2700.0, 20.0]),
        admin: false,
        account: Some(format!("acc{id}")),
        dead: Some(false),
        health: Some(200.0),
    }
}

#[test]
fn every_example_resource_starts_without_an_error() {
    let root = examples();
    let names = names(&root);
    assert_eq!(
        names,
        [
            "arena",
            "armory",
            "coffee-shop",
            "compatible",
            "compound",
            "emotes",
            "garage-props",
            "hud-demo",
            "nui-demo",
            "phone-demo",
            "valet",
            "wardrobe",
            "world-clock"
        ],
        "a new example is started by this test too"
    );
    let database =
        std::env::temp_dir().join(format!("romevi-examples-{}.sqlite", std::process::id()));
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let mut host = Host::with_world(
        root,
        database.clone(),
        names.clone(),
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert_eq!(host.running_names(), names);
    assert!(host.runtime.errors.is_empty(), "{:#?}", host.runtime.errors);

    // A player joins, the timers run a while, and the player leaves.
    host.players(vec![player(1)]);
    host.in_world(1, true);
    for second in 1..=5 {
        host.runtime.tick(
            std::time::Duration::from_secs(second),
            std::time::Duration::from_millis(20),
        );
        host.outgoing();
    }
    host.players(Vec::new());
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:#?}", host.runtime.errors);
    host.stop_all();
    assert!(host.runtime.errors.is_empty(), "{:#?}", host.runtime.errors);
    let _ = std::fs::remove_file(&database);
}

/// What the examples are written in: the scripting API's words, none of the old ones.
#[test]
fn the_examples_are_written_in_the_scripting_api() {
    let root = examples().join("[examples]");
    let old_lua = [
        "server_script",
        "shared_script",
        "fx_version",
        "AddEventHandler",
        "RegisterCommand",
        "RegisterNetEvent",
        "TriggerClientEvent",
        "TriggerEvent",
        "CreateThread",
        "SetTimeout",
        "Citizen",
        "GetPlayerName",
        "InvokeNative",
        "SendNUIMessage",
        "RegisterNUICallback",
        "SetNuiFocus",
        "GetResourceKvp",
        "SetResourceKvp",
        "CancelEvent",
        "vector3(",
        "json.",
    ];
    let old_page = [
        "GetParentResourceName",
        "fetch(",
        "addEventListener('message'",
    ];
    for path in files(&root) {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let shown = path.display();
        let words: &[&str] = match path.extension().and_then(|e| e.to_str()) {
            Some("lua") => &old_lua,
            Some("js") | Some("html") => &old_page,
            _ => &[],
        };
        for word in words {
            assert!(!text.contains(word), "{shown} uses `{word}`");
        }
        if path.file_name().is_some_and(|name| name == "manifest.lua") {
            assert!(text.contains("scripts {"), "{shown} lists no `scripts`");
        }
    }
}
