// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `player:SetWaypoint` and `player:ClearWaypoint` (waypoint.lua): each sends one native to the
//! player's game, and a position that is not three numbers on the map raises before anything is
//! sent, so a malformed call never moves or clears the player's waypoint.
use romevi_script::{Outbound, Runtime, ScriptPlayer};
use romevi_session::resource::{self, cache::CachedResource};
use serde_json::json;
use std::collections::BTreeMap;

/// `_SET_NEW_WAYPOINT_AT_COORD`'s hash, as the natives table lists it.
const SET_WAYPOINT: u64 = 0x43D5_F41A_ED04_7FF0;
/// `SET_WAYPOINT_OFF`'s hash, as the natives table lists it.
const WAYPOINT_OFF: u64 = 0xFDF2_CBC6_0573_BE17;
/// The player the tests route.
const PLAYER: u64 = 3;

const SCRIPT: &str = r#"
Command.Register('set', function()
    Player.Get(3):SetWaypoint(Vector3(120.5, -45.5, 30.25))
end)

Command.Register('list', function()
    Player.Get(3):SetWaypoint({ 1, 2, 3 })
end)

Command.Register('clear', function()
    Player.Get(3):ClearWaypoint()
end)

Command.Register('bad', function()
    local player = Player.Get(3)
    local nan = 0 / 0
    for _, value in ipairs({ 'here', true, 12, { x = 1, y = 2 }, Vector3(nan, 0, 0),
        Vector3(math.huge, 0, 0), Vector3(0, -40000, 0), { 'a', 'b', 'c' } }) do
        local ok = pcall(player.SetWaypoint, player, value)
        print(tostring(ok))
    end
    print(tostring((pcall(player.SetWaypoint, player))))
end)
"#;

fn bundle() -> CachedResource {
    let files = BTreeMap::from([
        ("manifest.lua".to_owned(), b"script 'main.lua'".to_vec()),
        ("main.lua".to_owned(), SCRIPT.as_bytes().to_vec()),
    ]);
    CachedResource {
        info: resource::ResourceInfo {
            name: "routes".into(),
            version_hash: resource::cache::version_hash(&files),
        },
        files,
    }
}

/// A runtime running the script, with the player here and their game ready.
fn started() -> Runtime {
    let mut runtime = Runtime::new();
    runtime.start(&bundle()).unwrap();
    runtime.player_joined(PLAYER);
    runtime.set_players(&[ScriptPlayer {
        id: PLAYER,
        name: "p3".into(),
        identifier: None,
        coords: None,
        dead: None,
        admin: false,
        account: None,
        health: None,
    }]);
    runtime.drain();
    runtime
}

/// The natives a command sent: their hash and arguments.
fn natives(runtime: &mut Runtime, command: &str) -> Vec<(u64, Vec<serde_json::Value>)> {
    runtime.command(0, command, true).unwrap();
    assert!(runtime.errors.is_empty(), "{:#?}", runtime.errors);
    runtime
        .drain()
        .into_iter()
        .filter_map(|out| match out {
            Outbound::Native {
                target, hash, args, ..
            } if u64::try_from(target) == Ok(PLAYER) => Some((hash, args)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_waypoint_is_set_at_the_position_and_cleared() {
    let mut runtime = started();
    assert_eq!(
        natives(&mut runtime, "set"),
        [(
            SET_WAYPOINT,
            vec![json!(120.5), json!(-45.5), json!(30.25), json!(0)]
        )]
    );
    assert_eq!(
        natives(&mut runtime, "list"),
        [(
            SET_WAYPOINT,
            vec![json!(1.0), json!(2.0), json!(3.0), json!(0)]
        )]
    );
    assert_eq!(natives(&mut runtime, "clear"), [(WAYPOINT_OFF, vec![])]);
}

#[test]
fn a_position_that_is_not_on_the_map_raises_and_sends_nothing() {
    let mut runtime = started();
    runtime.command(0, "bad", true).unwrap();
    assert!(runtime.errors.is_empty(), "{:#?}", runtime.errors);
    let out = runtime.drain();
    let printed: Vec<&str> = out
        .iter()
        .filter_map(|out| match out {
            Outbound::Log { message, .. } => Some(message.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(printed, ["false"; 9]);
    assert!(
        !out.iter().any(|out| matches!(out, Outbound::Native { .. })),
        "{out:?}"
    );
}
