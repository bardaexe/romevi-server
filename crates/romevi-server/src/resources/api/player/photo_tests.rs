// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `player:TakePhoto` with a camera as resources use it (the fixture in `tests.rs`, the server of
//! `spectate_tests.rs`): what the server refuses before anything goes to the player's game.
use super::spectate_tests::server;
use super::tests::{Fixture, player, run, seen, turn};
use romevi_session::Order;
use serde_json::json;
use std::sync::Arc;

const SCRIPT: &str = r#"
    Command.Register('snap', function(_, args)
        local player = Player.Get(tonumber(args[1]))
        local camera = { from = Vector3(tonumber(args[2]), 0, 20), lookAt = Vector3(0, 0, 0) }
        local ok, why = pcall(function() return player:TakePhoto(320, camera):Await() end)
        seen('snap', ok, tostring(why))
    end)
    Command.Register('watch', function()
        Player.Get(1):Spectate(Vector3(100, 200, 30))
    end)
    Command.Register('mistakes', function()
        local player = Player.Get(1)
        local _, nowhere = pcall(player.TakePhoto, player, 320, { from = Vector3(1, 0, 0) })
        local _, same = pcall(player.TakePhoto, player, 320, { from = Vector3(1, 0, 0), lookAt = Vector3(1, 0, 0) })
        local _, wide = pcall(player.TakePhoto, player, 320, { from = Vector3(1, 0, 0), lookAt = Vector3(0, 0, 0), fieldOfView = 170 })
        seen('mistakes', tostring(nowhere), tostring(same), tostring(wide))
    end)
"#;

/// The photos from a place ordered from player `id`'s game, by their camera's x.
fn ordered(host: &crate::resources::host::Host, id: u64) -> Vec<f32> {
    host.queues.get(&id).map_or_else(Vec::new, |queue| {
        queue
            .iter()
            .filter_map(|order| match order {
                Order::Photo(ask) => ask.camera.map(|camera| camera.from[0]),
                _ => None,
            })
            .collect()
    })
}

#[test]
fn a_photo_from_a_place_is_refused_unless_the_player_is_spawned_near_it_and_no_spectator() {
    let server = server();
    let fixture = Fixture::new(SCRIPT);
    std::fs::write(
        fixture.0.join("mode").join("manifest.toml"),
        "scripts = ['server.lua']\npermissions = { screenshots = 'For the tests' }",
    )
    .unwrap();
    let mut host = fixture.host(Some(Arc::downgrade(&server.shared)));
    host.players(vec![player(1), player(2)]);
    // Player 1's game confirmed a spawn; player 2's did not.
    super::spawned(&host.book, 1);
    turn(&mut host);
    run(&mut host, "snap 1 50");
    assert_eq!(ordered(&host, 1), [50.0], "near enough: asked of the game");
    assert!(seen(&mut host).is_empty(), "it waits for the game");
    run(&mut host, "snap 1 5000");
    run(&mut host, "snap 2 50");
    run(&mut host, "watch");
    run(&mut host, "snap 1 50");
    assert_eq!(ordered(&host, 1), [50.0], "nothing more went to the game");
    let refused = |why: &str| vec![json!("snap"), json!(false), json!(why)];
    assert_eq!(
        seen(&mut host),
        [
            refused("the camera is farther than 200 metres from the player"),
            refused("the player is not spawned"),
            refused("the player is spectating"),
        ]
    );
    run(&mut host, "mistakes");
    assert_eq!(
        seen(&mut host),
        [vec![
            json!("mistakes"),
            json!("mode/server.lua:14: player:TakePhoto: camera.lookAt must be a Vector3"),
            json!("mode/server.lua:15: player:TakePhoto: camera.lookAt must not be camera.from"),
            json!("mode/server.lua:16: player:TakePhoto: camera.fieldOfView is 5 to 120 degrees"),
        ]]
    );
}
