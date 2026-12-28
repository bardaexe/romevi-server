// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player the resources are told of before their game is ready for natives and in-game
//! functions (docs/design/SCRIPT-API.md, 8.3.2, phase 5 part B): what is sent to that game
//! waits for it, in order, and what waits for an answer gets it once the game is ready. A
//! player who leaves first takes the waiting with them, quietly.
use romevi_script::{Outbound, Runtime, ScriptPlayer};
use romevi_session::resource::{self, cache::CachedResource};
use serde_json::json;
use std::{collections::BTreeMap, time::Duration};

fn bundle(script: &str) -> CachedResource {
    let files = BTreeMap::from([
        (
            "manifest.toml".to_owned(),
            b"scripts = ['main.lua']".to_vec(),
        ),
        ("main.lua".to_owned(), script.as_bytes().to_vec()),
    ]);
    CachedResource {
        info: resource::ResourceInfo {
            name: "hud".into(),
            version_hash: resource::cache::version_hash(&files),
        },
        files,
    }
}

fn listed(ids: &[u64]) -> Vec<ScriptPlayer> {
    ids.iter()
        .map(|id| ScriptPlayer {
            id: *id,
            name: format!("p{id}"),
            identifier: None,
            coords: None,
            dead: None,
            admin: false,
            account: None,
            health: None,
        })
        .collect()
}

fn logs(out: &[Outbound]) -> Vec<String> {
    out.iter()
        .filter_map(|out| match out {
            Outbound::Log { message, .. } => Some(message.clone()),
            _ => None,
        })
        .collect()
}

/// What went to player `id`'s game, by kind: `define`, `run`, `send`, `cancel`, `native`.
fn to_game(out: &[Outbound], id: u64) -> Vec<&'static str> {
    out.iter()
        .filter_map(|out| match out {
            Outbound::Define { target, .. } if *target == id => Some("define"),
            Outbound::Run { player, .. } if *player == id => Some("run"),
            Outbound::Send { player, .. } if *player == id => Some("send"),
            Outbound::Cancel { player, .. } if *player == id => Some("cancel"),
            Outbound::Native { target, .. } if u64::try_from(*target) == Ok(id) => Some("native"),
            _ => None,
        })
        .collect()
}

fn tick(runtime: &mut Runtime, ms: u64) -> Vec<Outbound> {
    runtime.tick(Duration::from_millis(ms), Duration::from_millis(100));
    assert!(runtime.errors.is_empty(), "{:#?}", runtime.errors);
    runtime.drain()
}

const SCRIPT: &str = r#"
local Echo = InGameFunction(function(value) return value * 2 end)

Command.Register('use', function(_, args)
    local player = Player.Get(tonumber(args[1]))
    -- The game is not ready, but the player is here: nothing raises, nothing is refused.
    player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)
    local task = Echo:Run(player, 21)
    task:Send({ hello = true })
    assert(task:GetState() == 'pending')
    print('sent')
    print('doubled ' .. task:Await())
end)

Command.Register('health', function(_, args)
    local player = Player.Get(tonumber(args[1]))
    print('health ' .. player.Native.Await.Entity.GET_ENTITY_HEALTH(player))
end)

Command.Register('cancel', function(_, args)
    local task = Echo:Run(Player.Get(tonumber(args[1])), 1)
    assert(task:Cancel() == true and task:GetState() == 'rejected')
    print('cancelled')
end)

Command.Register('leaves', function(_, args)
    Echo:Run(Player.Get(tonumber(args[1])), 1):Await()
    print('never')
end)

Command.Register('absent', function()
    -- Nobody of this id is here: the run ends at once, and the thread that waits with it.
    Echo:Run(9, 1):Await()
    print('never')
end)
"#;

#[test]
fn what_is_sent_to_a_game_that_is_not_ready_waits_for_it() {
    let mut runtime = Runtime::new();
    runtime.start(&bundle(SCRIPT)).unwrap();
    // Players 3 to 5 are told of; their games are not ready for in-game functions yet.
    runtime.set_players(&listed(&[3, 4, 5]));
    runtime.drain();

    runtime.command(0, "use 3", true).unwrap();
    let out = tick(&mut runtime, 10);
    assert_eq!(logs(&out), ["sent"]);
    // The native goes at once: the server keeps it for the game, which takes it once ready.
    // The run and what was sent to it wait in the resource.
    assert_eq!(to_game(&out, 3), ["native"]);

    // The game is ready: the definitions first, then the run and what was sent to it.
    runtime.player_joined(3);
    let out = tick(&mut runtime, 20);
    assert_eq!(to_game(&out, 3), ["define", "run", "send"]);
    let task = out
        .iter()
        .find_map(|out| match out {
            Outbound::Run { task, .. } => Some(*task),
            _ => None,
        })
        .unwrap();
    runtime.function_done(3, task, &[json!(42)]);
    assert_eq!(logs(&tick(&mut runtime, 30)), ["doubled 42"]);

    // A native that waits for its answer, while the game is not ready, gets it once it is.
    runtime.command(0, "health 4", true).unwrap();
    let out = tick(&mut runtime, 40);
    let id = out
        .iter()
        .find_map(|out| match out {
            Outbound::Native { id, target: 4, .. } => Some(*id),
            _ => None,
        })
        .expect("the native is sent");
    assert!(logs(&out).is_empty());
    // A run cancelled before the game was ready never reaches it.
    runtime.command(0, "cancel 4", true).unwrap();
    assert_eq!(logs(&tick(&mut runtime, 50)), ["cancelled"]);
    runtime.player_joined(4);
    let out = tick(&mut runtime, 60);
    assert_eq!(to_game(&out, 4), ["define"]);
    assert!(runtime.native_result(4, id, None, &[json!(175)]));
    assert_eq!(logs(&tick(&mut runtime, 70)), ["health 175"]);

    // A player who leaves before their game was ready: the run ends, and the thread that waited
    // for it ends quietly. Nothing reaches a game.
    runtime.command(0, "leaves 5", true).unwrap();
    assert!(to_game(&tick(&mut runtime, 80), 5).is_empty());
    runtime.set_players(&listed(&[3, 4]));
    runtime.player_left(5);
    let out = tick(&mut runtime, 90);
    assert!(logs(&out).is_empty() && to_game(&out, 5).is_empty());
    // Should their game come back, it gets the definitions and nothing of the old run.
    runtime.player_joined(5);
    assert_eq!(to_game(&tick(&mut runtime, 100), 5), ["define"]);

    // Nobody of that id: the run ends at once, quietly.
    runtime.command(0, "absent", true).unwrap();
    let out = tick(&mut runtime, 110);
    assert!(logs(&out).is_empty() && to_game(&out, 9).is_empty());
}
