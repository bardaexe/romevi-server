// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players as the resources see them: spawned once their game confirms, and the events
//! a game may send.

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player, seen};
use romevi_session::{
    Error,
    resource::{self, Event},
};

#[test]
fn a_resource_spawns_players_and_the_server_shows_them_once_their_game_confirms() {
    let fixture = Fixture::new();
    fixture.resource(
        "spawner",
        "script 'server.lua'",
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
            .map(|event| event.name.clone())
            .collect::<Vec<_>>()
    };
    // Hidden until confirmed; the game is told where, with a one-time token, once it is in
    // free roam: not while its story still runs.
    assert!(
        host.outgoing()
            .iter()
            .any(|action| matches!(action, crate::resources::host::WorldAction::Despawn(1)))
    );
    assert!(!names(&host).contains(&"romevi:spawn".to_owned()));
    host.in_world(1, true);
    host.in_world(1, true);
    assert_eq!(
        names(&host)
            .iter()
            .filter(|name| *name == "romevi:spawn")
            .count(),
        1,
        "sent once"
    );
    let spawn = host.queues[&1]
        .iter()
        .find(|event| event.name == "romevi:spawn")
        .cloned()
        .expect("spawn sent");
    // 90 degrees, which the game takes in radians.
    let heading = spawn.args[0]["heading"].as_f64().unwrap();
    assert_eq!(spawn.args[0]["x"].as_f64(), Some(1.0));
    assert!(
        (heading - std::f64::consts::FRAC_PI_2).abs() < 1e-6,
        "{heading}"
    );
    let answer = |token: serde_json::Value| {
        Event::new("romevi:spawned", vec![token])
            .unwrap()
            .request()
            .unwrap()
    };
    assert!(matches!(
        host.frame(1, &answer(serde_json::json!("not-the-token"))),
        Err(Error::Resource)
    ));
    assert_eq!(host.frame(1, &answer(spawn.args[1].clone())).unwrap(), "OK");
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
        names(&host).ends_with(&["romevi:playerSpawned".to_owned()]),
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
        host.frame(1, &answer(spawn.args[1].clone())),
        Err(Error::Resource)
    ));
}

#[test]
fn events_are_rate_limited_queued_once_and_frame_bounded() {
    use crate::resources::Outgoing;
    use romevi_session::{FRAME_LIMIT, push};
    let fixture = Fixture::new();
    fixture.resource("quiet", "script 'server.lua'", "");
    let mut host = fixture.host(&["quiet"]);
    host.players(vec![player(1)]);
    // Games' events are not the resources': refused, yet counted against the rate.
    let ping = Event::new("ping", vec![serde_json::json!(1)])
        .unwrap()
        .request()
        .unwrap();
    for _ in 0..resource::MAX_EVENTS_PER_SECOND {
        assert!(matches!(host.frame(1, &ping), Err(Error::BadFrame)));
    }
    assert!(matches!(host.frame(1, &ping), Err(Error::Rate)));

    let queue = |host: &mut Host, event: Event| host.queues.get_mut(&1).unwrap().push_back(event);
    for n in 0..20 {
        queue(
            &mut host,
            Event::new("note", vec![serde_json::json!(n)]).unwrap(),
        );
    }
    let (send, stream) = std::sync::mpsc::channel();
    host.listen(1, 7, send);
    let batches = |stream: &std::sync::mpsc::Receiver<Outgoing>| {
        stream
            .try_iter()
            .filter_map(|outgoing| match outgoing {
                Outgoing::Events(tokens) => Some(tokens),
                Outgoing::Packets(_) | Outgoing::World => None,
            })
            .collect::<Vec<_>>()
    };
    let sent: Vec<Event> = batches(&stream)
        .into_iter()
        .flatten()
        .map(|token| Event::parse(&token).unwrap())
        .collect();
    assert_eq!(sent.len(), 20);
    for (n, event) in sent.iter().enumerate() {
        assert_eq!(event.args, [serde_json::json!(n)], "oldest first");
    }
    host.flush();
    assert!(batches(&stream).is_empty(), "each event is sent once");

    let large = "x".repeat(4000);
    for _ in 0..2 {
        queue(
            &mut host,
            Event::new("large", vec![serde_json::json!(large)]).unwrap(),
        );
    }
    host.flush();
    let sent = batches(&stream);
    assert_eq!(sent.len(), 2);
    for batch in &sent {
        assert!(batch.len() <= push::MAX_EVENTS);
        assert!(format!("EVENTS {}", batch.join(" ")).len() <= FRAME_LIMIT);
    }

    // The stream is gone: the next flush drops it.
    drop(stream);
    queue(
        &mut host,
        Event::new("note", vec![serde_json::json!(0)]).unwrap(),
    );
    host.flush();
    assert!(host.listeners.is_empty());
}
