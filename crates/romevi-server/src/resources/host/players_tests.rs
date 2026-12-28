// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players as the resources see them: spawned once their game confirms, and the events
//! a game may send.

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player, seen};
use romevi_session::{
    Error, Order,
    order::{self},
    resource::{self, Event},
};

#[test]
fn a_resource_spawns_players_and_the_server_shows_them_once_their_game_confirms() {
    let fixture = Fixture::new();
    fixture.resource(
        "spawner",
        "scripts = ['server.lua']",
        "
        Player.OnJoining(function(player) player:Spawn(Vector3(1.0, 2.0, 10.0), 90.0) end)
        Player.OnSpawned(function(player) seen('welcome', player.Id) end)
        Command.Register('later', function(player) player:Despawn() end)",
    );
    let mut host = fixture.host(&["spawner"]);
    host.players(vec![player(1)]);
    let names = |host: &Host| {
        host.queues[&1]
            .iter()
            .map(|order| order.name().to_owned())
            .collect::<Vec<_>>()
    };
    // Hidden until confirmed; the game is told where, with a one-time token, once it is in
    // free roam: not while its story still runs.
    assert!(
        host.outgoing()
            .iter()
            .any(|action| matches!(action, crate::resources::host::WorldAction::Despawn(1)))
    );
    assert!(!names(&host).contains(&order::SPAWN.to_owned()));
    host.in_world(1, true);
    host.in_world(1, true);
    assert_eq!(
        names(&host)
            .iter()
            .filter(|name| *name == order::SPAWN)
            .count(),
        1,
        "sent once"
    );
    let spawn = host.queues[&1]
        .iter()
        .find_map(|order| match order {
            Order::Spawn(spawn) => Some(spawn.clone()),
            _ => None,
        })
        .expect("spawn sent");
    // 90 degrees, which the game takes in radians.
    let heading = spawn.heading;
    assert_eq!(spawn.x, 1.0);
    assert!(
        (heading - std::f64::consts::FRAC_PI_2).abs() < 1e-6,
        "{heading}"
    );
    let answer = |token: &str| {
        let token = token.to_owned();
        romevi_session::packet::ToServer::Spawned(order::Spawned { token })
            .encode()
            .unwrap()
    };
    assert!(matches!(
        host.push(1, &answer("not-the-token")),
        Err(Error::Resource)
    ));
    host.push(1, &answer(&spawn.token)).unwrap();
    let prepared = host
        .outgoing()
        .into_iter()
        .find_map(|action| match action {
            crate::resources::host::WorldAction::Enter {
                player: 1,
                prepared,
                ..
            } => Some(prepared),
            _ => None,
        })
        .expect("enter the world");
    host.entered(1, &prepared);
    host.outgoing();
    assert!(
        names(&host).ends_with(&[order::SPAWN_TAKEN.to_owned()]),
        "{:?}",
        names(&host)
    );
    assert_eq!(
        seen(&mut host),
        [vec![serde_json::json!("welcome"), serde_json::json!(1)]]
    );
    // A resource can take the player out again.
    host.player_command(1, "/later");
    assert!(
        host.outgoing()
            .iter()
            .any(|action| matches!(action, crate::resources::host::WorldAction::Despawn(1)))
    );
    assert!(matches!(
        host.push(1, &answer(&spawn.token)),
        Err(Error::Resource)
    ));
}

#[test]
fn answers_are_rate_limited_and_orders_queued_once_and_frame_bounded() {
    use crate::resources::Outgoing;
    use romevi_session::packet;
    let fixture = Fixture::new();
    fixture.resource("quiet", "scripts = ['server.lua']", "");
    let mut host = fixture.host(&["quiet"]);
    host.players(vec![player(1)]);
    // Answers to a spawn that is not waiting: refused, yet counted against the rate.
    let guess = packet::ToServer::Spawned(order::Spawned {
        token: "0".repeat(32),
    })
    .encode()
    .unwrap();
    for _ in 0..resource::MAX_ANSWERS_PER_SECOND {
        assert!(matches!(host.push(1, &guess), Err(Error::Resource)));
    }
    assert!(matches!(host.push(1, &guess), Err(Error::Rate)));

    let queue = |host: &mut Host, order: Order| host.queues.get_mut(&1).unwrap().push_back(order);
    for amount in 0..20 {
        queue(&mut host, Order::Armour(order::Armour { amount }));
    }
    let (send, stream) = crate::resources::push_queue::channel();
    host.listen(1, 7, send);
    let batches = |stream: &crate::resources::push_queue::PushReceiver| {
        stream
            .try_iter()
            .filter_map(|outgoing| match outgoing {
                Outgoing::Packets(bytes) => Some(bytes),
                Outgoing::World | Outgoing::Unlocks => None,
            })
            .collect::<Vec<_>>()
    };
    let sent: Vec<Event> = batches(&stream)
        .iter()
        .flat_map(|bytes| crate::heard::orders_in(bytes))
        .collect();
    assert_eq!(sent.len(), 20);
    for (n, event) in sent.iter().enumerate() {
        assert_eq!(
            event.args,
            [serde_json::json!({"amount": n})],
            "oldest first"
        );
    }
    host.flush();
    assert!(batches(&stream).is_empty(), "each order is sent once");

    // Two orders that do not fit in one push frame together.
    let large = "x".repeat(packet::MAX_PACKET / 2);
    for _ in 0..2 {
        let token = large.clone();
        queue(&mut host, Order::SpawnTaken(order::SpawnTaken { token }));
    }
    host.flush();
    let sent = batches(&stream);
    assert_eq!(sent.len(), 2);
    for batch in &sent {
        assert!(batch.len() <= packet::MAX_PACKET);
        assert_eq!(crate::heard::orders_in(batch).len(), 1);
    }

    // The stream is gone: the next flush drops it.
    drop(stream);
    queue(&mut host, Order::Armour(order::Armour { amount: 0 }));
    host.flush();
    assert!(host.listeners.is_empty());
}
