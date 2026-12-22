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

/// A held join end to end: a resource that listens to `Player.OnConnecting` holds a game, which
/// hears `HELD` before its seat; another is refused with the resource's text.
#[test]
fn a_held_join_hears_its_hold_then_its_seat_and_a_refusal_carries_its_text() {
    use romevi_link::Connection;
    use romevi_session::{Error, Held};
    let fixture = Fixture::new();
    fixture.resource(
        "gate",
        "script 'server.lua'",
        "
        Player.OnConnecting(function(arrival)
            if arrival.Name == 'banned' then return arrival:Refuse('Banned: cheating') end
            arrival:Hold('Position 1 of 1', 0.5)
            Thread.Wait(0)
            arrival:Allow()
        end)",
    );
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server
        .set_resource_list(
            fixture.0.clone(),
            fixture.0.join("framework.sqlite"),
            vec!["gate".into()],
        )
        .unwrap();
    server.serve_in_background();
    let address = server.local_addr().unwrap();

    let mut shown: Vec<Held> = Vec::new();
    let game = Connection::join_held(address, "ana", "", &mut |held| shown.push(held.clone()))
        .expect("let in after the hold");
    assert_eq!(
        shown.first(),
        Some(&Held {
            message: "Position 1 of 1".into(),
            progress: Some(0.5),
        })
    );
    assert!(
        server
            .shared
            .lobby
            .lock()
            .unwrap()
            .seats
            .contains_key(&game.player_id)
    );

    let refused = Connection::join_held(address, "banned", "", &mut |_| {});
    let Err(error) = refused else {
        panic!("the resource refused");
    };
    assert!(
        matches!(&error, Error::Refused(text) if text == "Banned: cheating"),
        "{error}"
    );
    assert_eq!(error.to_string(), "Banned: cheating");
    assert_eq!(server.shared.connecting(), 0);
}

/// A development server's bot, a player without an account: a resource spawns it as anyone, by
/// a temporary identifier, and nothing of it is written down. The same server without
/// development mode lets no such player in.
#[test]
fn a_bot_on_a_development_server_is_spawned_and_leaves_nothing_behind() {
    use romevi_link::Connection;
    use romevi_session::{Pushed, order};
    use std::time::Duration;
    let fixture = Fixture::new();
    fixture.resource(
        "spawner",
        "script 'server.lua'",
        "Player.OnJoining(function(player) player:Spawn(Vector3(5.0, 6.0, 7.0), 0.0) end)",
    );
    let server = crate::Server::bind_accounts(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.set_accounts(
        crate::identity::auth::Auth::new(
            crate::store::accounts::Store::in_memory(),
            crate::identity::auth::portal::testing::keys(),
        )
        .unwrap(),
    );
    server
        .set_resource_list(
            fixture.0.clone(),
            fixture.0.join("framework.sqlite"),
            vec!["spawner".into()],
        )
        .unwrap();
    server.serve_in_background();
    let address = server.local_addr().unwrap();
    assert!(matches!(
        Connection::join(address, "bot", ""),
        Err(romevi_session::Error::Ticket)
    ));
    server.develop().unwrap();
    let mut bot = Connection::join(address, "bot", "").unwrap();
    let listener = bot.listen().unwrap();
    // The orders come in their own time; a server that sends none ends the wait here.
    let hear = |name: &str| loop {
        match listener.wait(Duration::from_secs(30)) {
            Some(Pushed::Packets(packets)) => {
                let orders = crate::heard::orders(packets);
                if let Some(order) = orders.into_iter().find(|order| order.name == name) {
                    return order;
                }
            }
            Some(Pushed::Closed(error)) => panic!("the push stream ended: {error}"),
            None => panic!("no {name} arrived"),
        }
    };
    bot.report_loaded(0).unwrap();
    let token = hear(order::SPAWN).args[0]["token"]
        .as_str()
        .unwrap()
        .to_owned();
    bot.push(&romevi_session::packet::ToServer::Spawned(order::Spawned {
        token,
    }))
    .unwrap();
    hear(order::SPAWN_TAKEN);
    let hub = &server.shared;
    let (spawned, profile, account) = hub.world(|world| {
        let seat = &world.seats[&bot.player_id];
        (seat.spawned, seat.profile.unwrap(), seat.account.clone())
    });
    assert!(spawned && crate::identity::temporary::is(profile));
    assert_eq!(account, None);
    // A ban is refused, and no store knows the profile.
    let player = bot.player_id.get();
    let connection = hub.world(|world| world.seats[&bot.player_id].connection);
    let command = crate::identity::moderation::parse(
        &format!("ban {player} test"),
        0,
        &[(player, connection)].into(),
    )
    .unwrap()
    .unwrap();
    let refused = hub.moderate(command).unwrap_err().to_string();
    assert!(refused.contains("no account to ban"), "{refused}");
    let store = hub.accounts.get().unwrap().store();
    assert!(store.profile(profile).unwrap().is_none());
    assert!(!store.is_banned(profile, 0).unwrap());
}

/// An error in a resource's `Resource.OnStopping` handler as the server stops is taken for the
/// log before the shutdown is answered: the server closes right after that answer, so an error
/// left for the next turn would never be said.
#[test]
fn an_error_in_a_stop_handler_is_logged_before_the_server_closes() {
    let fixture = Fixture::new();
    fixture.resource(
        "bank",
        "script 'server.lua'",
        "
        Resource.OnStopping(function(name)
            if name == 'bank' then error('the last save failed') end
        end)",
    );
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let mut host = fixture.host(&["bank"]);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    super::thread::shut_down(&server.shared, &mut host);
    assert!(host.runtime.names().is_empty(), "every resource stopped");
    assert!(
        host.runtime.errors.is_empty(),
        "left unsaid: {:?}",
        host.runtime.errors
    );
}
