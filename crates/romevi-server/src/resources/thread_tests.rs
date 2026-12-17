// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resource service end to end, over loopback.

use crate::resources::tests::Fixture;

/// The resource service end to end: a game on loopback is spawned by a resource, confirms it
/// with its token, and is shown; another game cannot answer with that token.
#[test]
fn a_game_confirms_its_spawn_through_the_service_and_only_with_its_own_token() {
    use romevi_link::Connection;
    use romevi_session::Pushed;
    use std::time::{Duration, Instant};
    let fixture = Fixture::new();
    fixture.resource(
        "spawner",
        "script 'server.lua'",
        "
        Player.OnJoining(function(player) player:Spawn(Vector3(5.0, 6.0, 7.0), 0.0) end)
        Player.OnSpawned(function(player) print('spawned ' .. player.Name) end)",
    );
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server
        .set_world(&fixture.0.join("world.sqlite"), None)
        .unwrap();
    server.set_accounts(
        crate::identity::auth::Auth::new(
            crate::store::accounts::Store::in_memory(),
            crate::identity::auth::portal::testing::keys(),
        )
        .unwrap(),
    );
    let tickets: Vec<String> = {
        let store = server.shared.accounts.get().unwrap().store();
        ["account-1", "account-2"]
            .iter()
            .map(|account| {
                let profile = store.sign_in(account, "Player", 0).unwrap();
                crate::identity::ticket::Key::stored_in(store)
                    .unwrap()
                    .issue(profile.id, u64::MAX / 2)
            })
            .collect()
    };
    server
        .set_resource_list(
            fixture.0.clone(),
            fixture.0.join("framework.sqlite"),
            vec!["spawner".into()],
        )
        .unwrap();
    server.serve_in_background();
    let address = server.local_addr().unwrap();
    let heard = |listener: &romevi_link::Listener, name: &str| {
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            let left = until
                .checked_duration_since(Instant::now())
                .unwrap_or_else(|| panic!("no {name} arrived"));
            match listener.wait(left) {
                Some(Pushed::Packets(packets)) => {
                    let orders = crate::heard::orders(packets);
                    if let Some(event) = orders.into_iter().find(|event| event.name == name) {
                        return event;
                    }
                }
                Some(Pushed::Closed(error)) => panic!("the push stream ended: {error}"),
                None => panic!("no {name} arrived"),
            }
        }
    };
    let mut game = Connection::join_as(address, "first", "", Some(&tickets[0])).unwrap();
    let listener = game.listen().unwrap();
    game.report_loaded(0).unwrap();
    let spawn = heard(&listener, romevi_session::order::SPAWN);
    let token = spawn.args[0]["token"].as_str().unwrap().to_owned();
    let answer =
        romevi_session::packet::ToServer::Spawned(romevi_session::order::Spawned { token });
    game.push(&answer).unwrap();
    heard(&listener, romevi_session::order::SPAWN_TAKEN);
    assert!(server.shared.lobby.lock().unwrap().seats[&game.player_id].spawned);

    let mut other = Connection::join_as(address, "second", "", Some(&tickets[1])).unwrap();
    other.report_loaded(0).unwrap();
    assert!(other.push(&answer).is_err());
}
