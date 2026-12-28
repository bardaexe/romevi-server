// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `player:Spectate`, `StopSpectating` and `IsSpectating` as resources use them (the fixture in
//! `tests.rs`), on a server whose seats are made directly.
use super::tests::{Fixture, player, run, seen, turn};
use crate::app::{Seat, SeatLink};
use romevi_session::{Motion, Player, PlayerId, Transform};
use serde_json::json;
use std::sync::Arc;
use std::time::Instant;

const SCRIPT: &str = r#"
    Command.Register('watch', function(_, args)
        local player = Player.Get(tonumber(args[1]))
        local ok, why
        if args[2] == 'here' then
            ok, why = player:Spectate(Vector3(100, 200, 30), Vector3(110, 200, 30))
        else
            ok, why = player:Spectate(Player.Get(tonumber(args[2])))
        end
        seen('watch', ok, why, player:IsSpectating())
    end)
    Command.Register('free', function(_, args)
        local player = Player.Get(tonumber(args[1]))
        local ok, why = player:StopSpectating()
        seen('free', ok, why, player:IsSpectating())
    end)
    Command.Register('mistakes', function()
        local player = Player.Get(1)
        local _, itself = pcall(player.Spectate, player, player)
        local _, nothing = pcall(player.Spectate, player, 'there')
        local _, look = pcall(player.Spectate, player, Player.Get(2), Vector3(1, 2, 3))
        seen('mistakes', tostring(itself), tostring(nothing), tostring(look))
    end)
"#;

/// A server with players 1 and 2 seated and in its world.
pub(super) fn server() -> crate::Server {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    for number in [1, 2] {
        server.shared.world(|lobby| {
            let id = PlayerId::new(number);
            let link = SeatLink::new(format!("token-{number}"), None);
            let connection = lobby.connect();
            let mut seat = Seat::new(link, connection, Instant::now());
            seat.loaded = Some(lobby.world_epoch);
            seat.spawned = true;
            lobby.seats.insert(id, seat);
            let at = Transform::new([number as f32, 0.0, 0.0], 0.0).unwrap();
            lobby.players.insert(
                id,
                Player {
                    id,
                    name: format!("p{number}"),
                    motion: Some(Motion {
                        sequence: 1,
                        transform: Some(at),
                    }),
                },
            );
        });
    }
    server
}

#[test]
fn a_resource_makes_a_player_spectate_and_lets_them_go() {
    let server = server();
    let fixture = Fixture::new(SCRIPT);
    let mut host = fixture.host(Some(Arc::downgrade(&server.shared)));
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    run(&mut host, "watch 1 here");
    run(&mut host, "watch 1 2");
    // A spectator is followed by nobody.
    run(&mut host, "watch 2 1");
    run(&mut host, "free 1");
    run(&mut host, "free 1");
    run(&mut host, "mistakes");
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("watch"), json!(true), json!(null), json!(true)],
            vec![json!("watch"), json!(true), json!(null), json!(true)],
            vec![json!("watch"), json!(false), json!("refused"), json!(false)],
            vec![json!("free"), json!(true), json!(null), json!(false)],
            vec![json!("free"), json!(true), json!(null), json!(false)],
            vec![
                json!("mistakes"),
                json!("mode/server.lua:20: player:Spectate: a player cannot spectate themselves"),
                json!(
                    "mode/server.lua:21: player:Spectate: argument 1 (target) must be a Player, \
                     an entity or a position"
                ),
                json!(
                    "mode/server.lua:22: player:Spectate: argument 2 (look) is only for a position"
                ),
            ],
        ]
    );
    let followed = server
        .shared
        .world(|world| world.spectating(PlayerId::new(1)));
    assert!(!followed);
}
