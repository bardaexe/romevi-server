// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's health set by a resource.

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player, seen};
use romevi_session::resource::Event;

/// A player's health set by a resource is the server's word, ordered to their game as damage
/// is. (Their weapon and armour: `players_are_spawned_moved_armed_and_heard_spawning`.)
#[test]
fn a_player_s_health_set_by_a_resource_is_ordered_to_their_game_as_damage() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let shared = &server.shared;
    let (member, _) = shared
        .join(&format!("JOIN {} guest p1 -", romevi_session::VERSION))
        .unwrap();
    let id = member.id;
    shared.request(&member, "LOADED 0 free-roam").unwrap();
    let pose = romevi_session::Transform::new([1.0, 2.0, 3.0], 0.0)
        .unwrap()
        .with_combat(Some(romevi_session::Combat {
            weapon: 0x1B06_D571,
            health: 150,
            max_health: 200,
            aim: None,
        }))
        .unwrap();
    let sync = romevi_session::state::Sync {
        epoch: 0,
        sequence: 1,
        ack: 0,
        base: 0,
        sample: Some(romevi_session::state::Packed::pack(pose)),
        reports: Vec::new(),
    }
    .encode(None);
    shared
        .sync(
            &crate::app::Requester {
                id,
                connection: member.connection,
            },
            &sync,
        )
        .unwrap();
    let (stream, orders) = std::sync::mpsc::channel();
    shared
        .streams
        .lock()
        .unwrap()
        .insert(id, (member.connection, stream));
    fixture.resource(
        "mode",
        "script 'server.lua'",
        "Command.Register('heal', function(_, args)
            seen('heal', Player.Get(tonumber(args[1])):SetHealth(120))
        end)",
    );
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["mode".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    host.players(vec![player(id.get())]);
    crate::resources::api::player::spawned(&host.book, id.get());
    host.console(&format!("heal {}", id.get())).unwrap();
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(
        seen(&mut host),
        [vec![
            serde_json::json!("heal"),
            serde_json::json!(true),
            serde_json::Value::Null
        ]]
    );
    let ordered: Vec<Event> = orders
        .try_iter()
        .flat_map(|outgoing| match outgoing {
            crate::resources::Outgoing::Events(tokens) => tokens,
            crate::resources::Outgoing::Packets(_) | crate::resources::Outgoing::World => {
                Vec::new()
            }
        })
        .map(|token| Event::parse(&token).unwrap())
        .collect();
    assert_eq!(
        ordered
            .iter()
            .find(|event| event.name == romevi_session::order::DAMAGE)
            .map(|event| event.args[0]["health"].clone()),
        Some(serde_json::json!(120.0))
    );
}
