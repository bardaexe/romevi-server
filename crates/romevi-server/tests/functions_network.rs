// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A headless client against a real server on a loopback socket: a server script defines
//! in-game functions, runs them in players' games, and gets what the games answer.

use romevi_link::{Connection, Listener};
use romevi_server::{Server, ServerOptions};
use romevi_session::{
    Pushed,
    packet::{ToClient, ToServer},
};
use serde_json::json;
use std::{
    io::{BufReader, Write},
    net::SocketAddr,
    path::PathBuf,
    time::{Duration, Instant},
};

struct Fixture {
    root: PathBuf,
    address: SocketAddr,
    console: std::io::PipeWriter,
}

const SCRIPT: &str = r#"
Shown = InGameFunction(function(health)
    local ped = Native.Player.PLAYER_PED_ID()
    Server.Report({ seen = health })
    Thread.Wait(0)
    return health * 2
end)
local Marker = InGameFunction(function(colour)
    while true do Thread.Wait(250) end
end)
Markers = Marker:RunForAll('red')

-- What the games answer comes back as natives the test can see.
Command.Register('hud', function(_, args)
    local player = Player.Get(tonumber(args[1]))
    local task = Shown:Run(player, 21)
    task:OnReport(function(data) player.Native.Entity.SET_ENTITY_HEADING(player, data.seen) end)
    local ok, value = pcall(task.Await, task)
    player.Native.Entity.SET_ENTITY_HEADING(player, ok and value or -1)
end, { restricted = true })
"#;

/// `fn:Run`, a task's messages and reports, and a key watched in every
/// game. What the games answer comes back as natives the test can see.
const TASKS: &str = r#"
local Show = InGameFunction(function(player, at)
    Server.OnMessage(function(data) Server.Report(data) end)
    Thread.Wait(0)
    return at
end)
Key.OnPressed('E', function(player)
    Thread.Wait(10)
    player.Native.Entity.SET_ENTITY_HEADING(player, 5)
end)
Command.Register('show', function(_, args)
    local player = Player.Get(tonumber(args[1]))
    local task = Show:Run(player, player, Vector3(1, 2, 3))
    task:OnReport(function(data)
        Thread.Wait(10)
        player.Native.Entity.SET_ENTITY_HEADING(player, data.n)
    end)
    task:Send({ n = 7 })
    local at = task:Await()
    player.Native.Entity.SET_ENTITY_HEADING(player, at.z)
end, { restricted = true })
"#;

impl Fixture {
    fn start() -> Self {
        Self::with(SCRIPT)
    }

    fn with(script: &str) -> Self {
        // One folder per fixture: the tests of this file run at the same time.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "romevi-functions-network-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let game = root.join("game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("manifest.toml"), "scripts = ['server.lua']").unwrap();
        std::fs::write(game.join("server.lua"), script).unwrap();
        let server = Server::bind(ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        server.set_world(&root.join("world.sqlite"), None).unwrap();
        server
            .set_resource_list(
                root.clone(),
                root.join("framework.sqlite"),
                vec!["game".into()],
            )
            .unwrap();
        let (input, console) = std::io::pipe().unwrap();
        server.resource_console_from(BufReader::new(input)).unwrap();
        let address = server.local_addr().unwrap();
        // The server thread ends with the test process.
        std::thread::spawn(move || server.run());
        Self {
            root,
            address,
            console,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// What the server pushes next: the first packets within 5 s, and any right behind them.
fn packets(listener: &Listener) -> Vec<ToClient> {
    let until = Instant::now() + Duration::from_secs(5);
    let mut taken = Vec::new();
    while taken.is_empty() {
        let left = until.saturating_duration_since(Instant::now());
        match listener.wait(left) {
            Some(Pushed::Packets(packets)) => taken.extend(not_orders(packets)),
            Some(Pushed::Closed(error)) => panic!("the push stream ended: {error}"),
            None => panic!("no packet arrived"),
        }
    }
    while let Some(pushed) = listener.wait(Duration::from_millis(100)) {
        match pushed {
            Pushed::Packets(packets) => taken.extend(not_orders(packets)),
            Pushed::Closed(error) => panic!("the push stream ended: {error}"),
        }
    }
    taken
}

fn heading(packet: &ToClient) -> f64 {
    match packet {
        ToClient::Native { args, .. } => args[1].as_f64().unwrap(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_server_script_runs_in_game_functions_and_hears_what_the_games_answer() {
    let mut fixture = Fixture::start();
    let mut a = Connection::join(fixture.address, "alice", "").unwrap();
    let heard_a = a.listen().unwrap();

    // At join: both definitions, as text with their place, then alice's part of the run for
    // everyone.
    let joined = packets(&heard_a);
    let defined: Vec<_> = joined
        .iter()
        .filter_map(|packet| match packet {
            ToClient::Define {
                resource, function, ..
            } => Some((resource, function)),
            _ => None,
        })
        .collect();
    assert_eq!(defined.len(), 2, "{joined:?}");
    let (resource, shown) = defined[0];
    assert_eq!(resource, "game");
    assert_eq!((shown.file.as_str(), shown.line), ("game/server.lua", 2));
    assert!(shown.source.starts_with("function(health)"));
    assert!(shown.source.ends_with("return health * 2\nend"));
    assert_eq!(shown.names, ["Shown"]);
    assert!(defined[1].1.names.is_empty(), "a local is no global name");
    let marker = &defined[1].1.hash;
    assert!(joined.iter().any(|packet| matches!(
        packet,
        ToClient::Run { function, args, .. } if function == marker && args == &[json!("red")]
    )));

    // A run: the report and the result reach the script, as the player's word.
    writeln!(fixture.console, "hud {}", a.player_id.get()).unwrap();
    let ran = packets(&heard_a);
    let task = match ran.as_slice() {
        [
            ToClient::Run {
                task,
                function,
                args,
                ..
            },
        ] if function == &shown.hash => {
            assert_eq!(args, &[json!(21)]);
            *task
        }
        other => panic!("{other:?}"),
    };
    // Another player cannot answer for alice's game.
    let mut b = Connection::join(fixture.address, "bob", "").unwrap();
    let heard_b = b.listen().unwrap();
    let later = packets(&heard_b);
    assert_eq!(
        later
            .iter()
            .filter(|packet| matches!(packet, ToClient::Define { .. }))
            .count(),
        2
    );
    assert!(
        later
            .iter()
            .any(|packet| matches!(packet, ToClient::Run { function, .. } if function == marker)),
        "a player who joins later gets the run for everyone: {later:?}"
    );
    b.push(&ToServer::Done {
        task,
        results: vec![json!(999)],
    })
    .unwrap();
    a.push(&ToServer::Report {
        task,
        data: json!({"seen": 21}),
    })
    .unwrap();
    assert_eq!(heading(&packets(&heard_a)[0]), 21.0);
    a.push(&ToServer::Done {
        task,
        results: vec![json!(42)],
    })
    .unwrap();
    assert_eq!(heading(&packets(&heard_a)[0]), 42.0);

    // A run that fails in the game fails the task.
    writeln!(fixture.console, "hud {}", a.player_id.get()).unwrap();
    let task = match packets(&heard_a).as_slice() {
        [ToClient::Run { task, .. }] => *task,
        other => panic!("{other:?}"),
    };
    a.push(&ToServer::Failed {
        task,
        error: "game/server.lua:5: attempt to call a nil value".into(),
    })
    .unwrap();
    assert_eq!(heading(&packets(&heard_a)[0]), -1.0);
}

#[test]
fn the_scripting_api_runs_a_function_and_hears_its_reports_its_result_and_keys() {
    let mut fixture = Fixture::with(TASKS);
    let mut a = Connection::join(fixture.address, "alice", "").unwrap();
    let heard_a = a.listen().unwrap();
    let me = a.player_id.get();

    // At join: the definition, then the key's watcher (ROME VI's own function) for everyone.
    let joined = packets(&heard_a);
    let keys = joined
        .iter()
        .find_map(|packet| match packet {
            ToClient::Run {
                task,
                function,
                args,
                ..
            } if function == "romevi:keys" => {
                assert_eq!(args, &[json!({ "key": 0x45 })]);
                Some(*task)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("{joined:?}"));

    // A run: the player goes as itself for the game to find, a vector as its fields; the
    // message follows it.
    writeln!(fixture.console, "show {me}").unwrap();
    let ran = packets(&heard_a);
    let task = match ran.as_slice() {
        [
            ToClient::Run { task, args, .. },
            ToClient::Send { task: to, data, .. },
        ] => {
            assert_eq!(
                args,
                &[
                    json!({ "romevi:player": me }),
                    json!({ "x": 1.0, "y": 2.0, "z": 3.0 })
                ]
            );
            assert_eq!((*to, data), (*task, &json!({ "n": 7 })));
            *task
        }
        other => panic!("{other:?}"),
    };
    // The report reaches a handler that waits; then the result, a Vector3 again.
    a.push(&ToServer::Report {
        task,
        data: json!({ "n": 7 }),
    })
    .unwrap();
    let said = packets(&heard_a);
    match said.as_slice() {
        [ToClient::Native { args, .. }] => {
            assert_eq!(args, &[json!({ "player": me }), json!(7.0)]);
        }
        other => panic!("{other:?}"),
    }
    a.push(&ToServer::Done {
        task,
        results: vec![json!({ "x": 1.0, "y": 2.0, "z": 3.0 })],
    })
    .unwrap();
    assert_eq!(heading(&packets(&heard_a)[0]), 3.0);

    // The key: the watcher reports a press; the hook's handler waits, then answers.
    a.push(&ToServer::Report {
        task: keys,
        data: json!(true),
    })
    .unwrap();
    assert_eq!(heading(&packets(&heard_a)[0]), 5.0);
}

/// The packets of `packets` that are not the server's orders, which come on their own (the
/// world's clock, the relationship groups) and are not what these tests look at.
fn not_orders(packets: Vec<ToClient>) -> Vec<ToClient> {
    packets
        .into_iter()
        .filter(|packet| !matches!(packet, ToClient::Order(_)))
        .collect()
}
