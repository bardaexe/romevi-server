// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `player:SetSkyHold` and `GetSkyHold` as resources use them: the held player's game is sent
//! its world again and nobody else's, the hold reads back, wrong values raise, and it ends with
//! the resource and the player.

use crate::resources::Outgoing;
use crate::resources::host::Host;
use crate::resources::push_queue::{PushReceiver, channel};
use crate::resources::tests::{Fixture, player, seen};
use romevi_session::PlayerId;
use serde_json::{Value, json};

/// Seconds in an hour.
const HOUR: u32 = 3600;
/// Seconds in a minute.
const MINUTE: u32 = 60;

/// A server with no players and no background threads.
fn server() -> crate::Server {
    crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

/// A player who joined `server`, with a push stream of their own: their id and what reaches it.
fn joined(server: &crate::Server, name: &str) -> (PlayerId, PushReceiver) {
    let shared = &server.shared;
    let (member, _) = shared
        .join(&format!("JOIN {} guest {name} -", romevi_session::VERSION))
        .unwrap();
    let (stream, orders) = channel();
    let id = member.id;
    shared
        .streams
        .lock()
        .unwrap()
        .insert(id, (member.connection, stream));
    (id, orders)
}

/// How many times the world was sent again on a push stream since the last call.
fn worlds(orders: &PushReceiver) -> usize {
    orders
        .try_iter()
        .filter(|outgoing| matches!(outgoing, Outgoing::World))
        .count()
}

const SCRIPT: &str = "
    local kept
    Command.Register('hold', function(_, args)
        local hold = { hour = tonumber(args[2]), minute = tonumber(args[3]) }
        if args[4] then hold.weather = tonumber(args[4]) end
        seen('hold', Player.Get(tonumber(args[1])):SetSkyHold(hold))
    end)
    Command.Register('release', function(_, args)
        seen('release', Player.Get(tonumber(args[1])):SetSkyHold(nil))
    end)
    Command.Register('read', function(_, args)
        local held = Player.Get(tonumber(args[1])):GetSkyHold()
        if held then seen('read', held.hour, held.minute, held.weather) else seen('read', nil) end
    end)
    Command.Register('keep', function(_, args) kept = Player.Get(tonumber(args[1])) end)
    Command.Register('left', function()
        seen('left', kept:SetSkyHold({ hour = 1 }))
        seen('left', kept:GetSkyHold() == nil)
    end)
    Command.Register('mistakes', function(_, args)
        local target = Player.Get(tonumber(args[1]))
        local function why(hold) return select(2, pcall(target.SetSkyHold, target, hold)) end
        seen('mistakes', why(12), why({ hour = 24 }), why({ hour = 5, minute = 60 }),
            why({ hour = 1.5 }), why({ hour = 1, wheather = 'CLEAR' }), why({ hour = 1, weather = '' }))
    end)";

/// A host running the resource `photo` (`SCRIPT`) on `server`.
fn host(fixture: &Fixture, server: &crate::Server) -> Host {
    fixture.resource("photo", "scripts = ['server.lua']", SCRIPT);
    Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["photo".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap()
}

#[test]
fn a_hold_reaches_only_its_player_reads_back_and_ends_with_the_resource() {
    let (fixture, server) = (Fixture::new(), server());
    let shared = &server.shared;
    let (one, first) = joined(&server, "p1");
    let (two, second) = joined(&server, "p2");
    let mut host = host(&fixture, &server);
    host.players(vec![player(one.get()), player(two.get())]);
    host.outgoing();
    worlds(&first);
    worlds(&second);
    let (number, other) = (one.get(), two.get());
    for line in [
        format!("read {number}"),
        format!("hold {number} 21 30 5"),
        format!("read {number}"),
        format!("read {other}"),
    ] {
        host.console(&line).unwrap();
    }
    host.outgoing();
    assert_eq!((worlds(&first), worlds(&second)), (1, 0));
    let (place, _) = shared.place_of(one);
    assert_eq!(place.sky.seconds, 21 * HOUR + 30 * MINUTE);
    assert_eq!((place.sky.weather, place.sky.frozen), (5, true));
    assert!(
        !shared.place_of(two).0.sky.frozen,
        "the other player's is the bucket's"
    );
    // The same again sends nothing; letting go sends the bucket's sky.
    host.console(&format!("hold {number} 21 30 5")).unwrap();
    assert_eq!(worlds(&first), 0);
    host.console(&format!("release {number}")).unwrap();
    host.console(&format!("read {number}")).unwrap();
    assert_eq!((worlds(&first), worlds(&second)), (1, 0));
    assert!(!shared.place_of(one).0.sky.frozen);
    // Held again, then the resource stops: the hold goes with it.
    host.console(&format!("hold {number} 6 0")).unwrap();
    worlds(&first);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    host.outgoing();
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("read"), Value::Null],
            vec![json!("hold"), json!(true), Value::Null],
            vec![json!("read"), json!(21), json!(30), json!(5)],
            vec![json!("read"), Value::Null],
            vec![json!("hold"), json!(true), Value::Null],
            vec![json!("release"), json!(true), Value::Null],
            vec![json!("read"), Value::Null],
            vec![json!("hold"), json!(true), Value::Null],
        ]
    );
    host.stop_all();
    assert_eq!((worlds(&first), worlds(&second)), (1, 0));
    assert!(!shared.place_of(one).0.sky.frozen);
}

#[test]
fn wrong_values_raise_and_a_player_who_left_is_gone() {
    let (fixture, server) = (Fixture::new(), server());
    let (one, _first) = joined(&server, "p1");
    let mut host = host(&fixture, &server);
    host.players(vec![player(one.get()), player(9)]);
    host.console(&format!("mistakes {}", one.get())).unwrap();
    // Listed to the resources but holding no seat here, then left: gone either way.
    host.console("keep 9").unwrap();
    host.console("left").unwrap();
    host.players(vec![player(one.get())]);
    host.console("left").unwrap();
    host.outgoing();
    let lines = seen(&mut host);
    let mistakes: Vec<String> = lines[0][1..]
        .iter()
        .map(|why| why.as_str().unwrap_or_default().to_owned())
        .collect();
    let expected = [
        "argument 1 (hold) is a table",
        "argument 1 (hold.hour) is 0 to 23, not 24",
        "argument 1 (hold.minute) is 0 to 59, not 60",
        "hold.hour",
        "Did you mean 'weather'?",
        "argument 1 (hold.weather) must not be empty",
    ];
    for (why, part) in mistakes.iter().zip(expected) {
        assert!(why.contains(part), "{why} should say {part}");
    }
    assert_eq!(mistakes.len(), expected.len());
    let gone = [json!("left"), json!(false), json!("gone")];
    assert_eq!(
        lines[1..],
        [
            gone.to_vec(),
            vec![json!("left"), json!(true)],
            gone.to_vec(),
            vec![json!("left"), json!(true)]
        ]
    );
}
