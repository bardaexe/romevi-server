// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `player:SetShape` and `GetShape`: one shape per player that every resource reads, told to
//! every game, given back when its resource stops; a wrong shape raises.

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player, seen};
use romevi_session::order::PLAYER_SHAPES;
use romevi_session::resource::Event;
use serde_json::{Value, json};

/// A server with no players and no background threads.
fn server() -> crate::Server {
    crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

/// The `playerShapes` orders that reached a push stream, by their players' entries.
fn shapes(orders: &std::sync::mpsc::Receiver<crate::resources::Outgoing>) -> Vec<Value> {
    let ordered: Vec<Event> = orders
        .try_iter()
        .flat_map(|outgoing| match outgoing {
            crate::resources::Outgoing::Packets(bytes) => crate::heard::orders_in(&bytes),
            crate::resources::Outgoing::World => Vec::new(),
        })
        .collect();
    ordered
        .iter()
        .filter(|event| event.name == PLAYER_SHAPES)
        .map(|event| event.args[0]["players"].clone())
        .collect()
}

#[test]
fn a_shape_is_kept_read_by_every_resource_told_to_the_games_and_given_back_on_stop() {
    let fixture = Fixture::new();
    let server = server();
    let shared = &server.shared;
    let (member, _) = shared
        .join(&format!("JOIN {} guest p1 -", romevi_session::VERSION))
        .unwrap();
    let id = member.id;
    let (stream, orders) = std::sync::mpsc::channel();
    shared
        .streams
        .lock()
        .unwrap()
        .insert(id, (member.connection, stream));
    fixture.resource(
        "gym",
        "script 'server.lua'",
        "Command.Register('train', function(_, args)
            seen('train', Player.Get(tonumber(args[1])):SetShape({ biceps = 0.5, size = 1.25 }))
        end)
        Command.Register('wrong', function(_, args)
            Player.Get(tonumber(args[1])):SetShape({ nose = 1 })
        end)",
    );
    fixture.resource(
        "admin",
        "script 'server.lua'",
        "Command.Register('read', function(_, args)
            local shape = Player.Get(tonumber(args[1])):GetShape()
            seen('read', shape and shape.biceps, shape and shape.size)
        end)",
    );
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["gym".into(), "admin".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    host.players(vec![player(id.get())]);
    for command in ["read", "train", "read"] {
        host.console(&format!("{command} {}", id.get())).unwrap();
    }
    assert!(host.console(&format!("wrong {}", id.get())).is_err());
    host.console("stop gym").unwrap();
    host.console(&format!("read {}", id.get())).unwrap();
    host.outgoing();
    let (gym, admin): (Vec<_>, Vec<_>) = seen(&mut host)
        .into_iter()
        .partition(|line| line[0] == "train");
    assert_eq!(gym, [vec![json!("train"), json!(true), Value::Null]]);
    assert_eq!(
        admin,
        [
            vec![json!("read"), Value::Null, Value::Null],
            vec![json!("read"), json!(0.5), json!(1.25)],
            vec![json!("read"), Value::Null, Value::Null],
        ]
    );
    // Every game heard the shape, then their own build back when the gym stopped.
    let player = id.get();
    assert_eq!(
        shapes(&orders),
        [
            json!([[player, {"controls": [["biceps", 0.5]], "size": 1.25}]]),
            json!([[player, {}]]),
        ]
    );
}
