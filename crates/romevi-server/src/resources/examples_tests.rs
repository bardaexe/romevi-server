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
fn every_example_resource_starts_without_an_error_or_a_warning() {
    let root = examples();
    let names = names(&root);
    assert_eq!(
        names,
        [
            "arena",
            "armory",
            "atm-page",
            "atm-screen",
            "characters",
            "chat",
            "coffee-shop",
            "compatible",
            "compound",
            "emotes",
            "garage-props",
            "gfx-hud",
            "hud-demo",
            "nui-demo",
            "pause-garage",
            "phone-demo",
            "textures",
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
    let warned: Vec<&String> = names
        .iter()
        .filter(|name| host.runtime.warnings(name) != 0)
        .collect();
    assert!(warned.is_empty(), "these start with a warning: {warned:?}");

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

/// The chat example: a line goes to everyone, a refused command's answer to its player only, a
/// line too long or past the rate is refused with a notice, and the rate's window passes with
/// the server's clock.
#[test]
fn the_chat_example_sends_lines_answers_commands_and_keeps_its_limits() {
    use romevi_session::packet::{ToClient, ToServer};
    let database =
        std::env::temp_dir().join(format!("romevi-chat-example-{}.sqlite", std::process::id()));
    let mut host = Host::with_starts(examples(), database.clone(), vec!["chat".into()]).unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    host.players(vec![player(1), player(2)]);
    host.in_world(1, true);
    host.in_world(2, true);
    // What each player's page was sent since the last call: (action, text).
    let heard = |host: &mut Host, id: u64| -> Vec<(String, String)> {
        host.outgoing();
        romevi_session::packet::lines(&host.pull(id))
            .filter_map(|line| match ToClient::decode(line).unwrap() {
                ToClient::NuiMessage { resource, data } if resource == "chat" => Some((
                    data["action"].as_str().unwrap_or_default().to_owned(),
                    data["text"].as_str().unwrap_or_default().to_owned(),
                )),
                _ => None,
            })
            .collect()
    };
    let lines = |heard: &[(String, String)], action: &str| {
        heard.iter().filter(|(kind, _)| kind == action).count()
    };
    let mut call = 0;
    let mut send = |host: &mut Host, text: &str| {
        call += 1;
        let packet = ToServer::NuiCallback {
            resource: "chat".into(),
            name: "send".into(),
            id: call,
            body: serde_json::json!({ "text": text }),
        };
        host.push(1, &packet.encode().unwrap()).unwrap();
    };
    let tick = |host: &mut Host, seconds: u64| {
        host.runtime.tick(
            std::time::Duration::from_secs(seconds),
            std::time::Duration::from_millis(100),
        );
    };
    tick(&mut host, 1);
    heard(&mut host, 1);
    heard(&mut host, 2);
    // A line reaches everyone, with the spaces around it cut.
    send(&mut host, "  hello  ");
    assert!(heard(&mut host, 2).contains(&("line".into(), "hello".into())));
    assert!(heard(&mut host, 1).contains(&("line".into(), "hello".into())));
    // Too long: refused with a notice, and nobody else hears it.
    send(&mut host, &"x".repeat(300));
    assert_eq!(lines(&heard(&mut host, 1), "notice"), 1);
    assert_eq!(lines(&heard(&mut host, 2), "line"), 0);
    // Four more lines fill the five of the window; the sixth is refused.
    for n in 2..=6 {
        send(&mut host, &format!("line {n}"));
    }
    let first = heard(&mut host, 1);
    assert_eq!(lines(&first, "line"), 4, "{first:?}");
    assert_eq!(lines(&first, "notice"), 1, "{first:?}");
    // Once the window has passed on the server's clock, they may write again.
    tick(&mut host, 12);
    heard(&mut host, 2);
    send(&mut host, "later");
    assert!(heard(&mut host, 2).contains(&("line".into(), "later".into())));
    assert!(heard(&mut host, 1).contains(&("line".into(), "later".into())));
    // A command they may not run: the server's answer shows in their page only.
    send(&mut host, "/kick 2 no");
    let mut answered = Vec::new();
    for _ in 0..4 {
        tick(&mut host, 13);
        answered.extend(heard(&mut host, 1));
    }
    assert_eq!(lines(&answered, "line"), 1, "{answered:?}");
    assert_eq!(lines(&heard(&mut host, 2), "line"), 0);
    assert!(host.runtime.errors.is_empty(), "{:#?}", host.runtime.errors);
    host.stop_all();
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
