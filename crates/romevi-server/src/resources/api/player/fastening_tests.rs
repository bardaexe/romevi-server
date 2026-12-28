// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `player:AttachTo`, `Detach`, `GetAttachedTo`, `GetAttached` and `Player.OnDetached`: what a
//! resource asks, what it reads back, what every game is told, and the hook.

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player, seen};
use romevi_session::order::FASTENED;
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

/// The `fastened` orders that reached a push stream.
fn fastened(orders: &crate::resources::push_queue::PushReceiver) -> Vec<Value> {
    orders
        .try_iter()
        .flat_map(|outgoing| match outgoing {
            crate::resources::Outgoing::Packets(bytes) => crate::heard::orders_in(&bytes),
            crate::resources::Outgoing::World | crate::resources::Outgoing::Unlocks => Vec::new(),
        })
        .filter(|event| event.name == FASTENED)
        .map(|event| event.args[0].clone())
        .collect()
}

#[test]
fn a_player_attached_reads_back_every_game_is_told_and_detach_lets_go_once() {
    let fixture = Fixture::new();
    let server = server();
    let shared = &server.shared;
    let mut ids = Vec::new();
    let mut streams = Vec::new();
    // Kept: a member dropped is a connection ended.
    let mut members = Vec::new();
    for name in ["p1", "p2"] {
        let (member, _) = shared
            .join(&format!("JOIN {} guest {name} -", romevi_session::VERSION))
            .unwrap();
        let (stream, orders) = crate::resources::push_queue::channel();
        shared
            .streams
            .lock()
            .unwrap()
            .insert(member.id, (member.connection, stream));
        ids.push(member.id);
        streams.push(orders);
        members.push(member);
    }
    shared.world(|world| {
        let epoch = world.world_epoch;
        for seat in world.seats.values_mut() {
            (seat.loaded, seat.spawned) = (Some(epoch), true);
        }
    });
    // Each game shows the other player: it is told of both.
    for (viewer, other) in [(ids[0], ids[1]), (ids[1], ids[0])] {
        shared.scope_view(viewer, ([other].into(), Default::default()));
    }
    fixture.resource(
        "escort",
        "scripts = ['server.lua']",
        "Command.Register('go', function(_, args)
            local one, two = Player.Get(tonumber(args[1])), Player.Get(tonumber(args[2]))
            seen('self', one:AttachTo(one))
            seen('attach', one:AttachTo(two, { bone = 'SKEL_Spine3', offset = Vector3(0, 0.5, 0) }))
            local to, how = one:GetAttachedTo()
            seen('to', to.Id, how.bone == Hash.Of('SKEL_Spine3'), how.offset.y, how.collision)
            seen('carries', #two:GetAttached(), two:GetAttached()[1].Id, #one:GetAttached())
            seen('detach', one:Detach(), one:Detach(), one:GetAttachedTo())
        end)
        Player.OnDetached(function(player, target, reason)
            seen('heard', player.Id, target and target.Id, reason)
        end)",
    );
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["escort".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    host.players(ids.iter().map(|id| player(id.get())).collect());
    let (one, two) = (ids[0].get(), ids[1].get());
    host.console(&format!("go {one} {two}")).unwrap();
    // What the world tells the resources of an ending reaches the hook.
    let ended = Event::new(
        crate::world::fastenings::PLAYER_DETACHED,
        vec![json!(one), json!(two), json!("target-died")],
    )
    .unwrap();
    host.lifecycle(&ended, one);
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("self"), json!(false), json!("invalid")],
            vec![json!("attach"), json!(true)],
            vec![
                json!("to"),
                json!(two),
                json!(true),
                json!(0.5),
                json!(false)
            ],
            vec![json!("carries"), json!(1), json!(one), json!(0)],
            vec![json!("detach"), json!(true), json!(false), Value::Null],
            vec![json!("heard"), json!(one), json!(two), json!("target-died")],
        ]
    );
    // Both games heard the fastening, then the list without it.
    for orders in &streams {
        let told = fastened(orders);
        assert_eq!(told.len(), 2, "{told:?}");
        assert_eq!(told[0]["all"][0]["subject"], one);
        assert_eq!(told[0]["all"][0]["target"], two);
        assert_eq!(told[1]["all"], json!([]));
    }
}
