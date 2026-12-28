// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's health and armour set by a resource: both the world's.

use crate::resources::host::{Host, WorldAction};
use crate::resources::push_queue::PushReceiver;
use crate::resources::tests::{Fixture, player, seen};
use crate::world::decisions::Outgoing;
use romevi_session::PlayerId;
use romevi_session::resource::Event;
use serde_json::{Value, json};

fn server() -> crate::Server {
    crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

/// One player in `server`'s world, whose game reported 150 of 200 health: their seat (held
/// while it lives), their id and the orders to their game; and a host of the resource `mode`
/// running `script` on that world.
fn seated<'a>(
    server: &'a crate::Server,
    fixture: &Fixture,
    script: &str,
) -> (impl Sized + 'a, PlayerId, PushReceiver, Host) {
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
    let (stream, orders) = crate::resources::push_queue::channel();
    shared
        .streams
        .lock()
        .unwrap()
        .insert(id, (member.connection, stream));
    fixture.resource("mode", "scripts = ['server.lua']", script);
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["mode".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    host.players(vec![player(id.get())]);
    (member, id, orders, host)
}

/// The orders that reached the player's game, as events.
fn ordered(orders: &PushReceiver) -> Vec<Event> {
    orders
        .try_iter()
        .flat_map(|outgoing| match outgoing {
            Outgoing::Packets(bytes) => crate::heard::orders_in(&bytes),
            Outgoing::World | Outgoing::Unlocks => Vec::new(),
        })
        .collect()
}

/// A player's health set by a resource is the server's word, ordered to their game as damage
/// is. (Their weapon: `players_are_spawned_moved_armed_and_heard_spawning`.)
#[test]
fn a_player_s_health_set_by_a_resource_is_ordered_to_their_game_as_damage() {
    let (fixture, server) = (Fixture::new(), server());
    let (_seat, id, orders, mut host) = seated(
        &server,
        &fixture,
        "Command.Register('heal', function(_, args)
            seen('heal', Player.Get(tonumber(args[1])):SetHealth(120))
        end)",
    );
    crate::resources::api::player::spawned(&host.book, id.get());
    host.console(&format!("heal {}", id.get())).unwrap();
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(
        seen(&mut host),
        [vec![json!("heal"), json!(true), Value::Null]]
    );
    assert_eq!(
        ordered(&orders)
            .iter()
            .find(|event| event.name == romevi_session::order::DAMAGE)
            .map(|event| event.args[0]["health"].clone()),
        Some(json!(120.0))
    );
}

/// A player's armour set by a resource is the world's: read back from it, ordered to their
/// game at once, and given again after each spawn their game confirms.
#[test]
fn a_player_s_armour_is_the_world_s_and_given_again_after_a_spawn() {
    let (fixture, server) = (Fixture::new(), server());
    let (_seat, id, orders, mut host) = seated(
        &server,
        &fixture,
        "Command.Register('armour', function(_, args)
            local player = Player.Get(tonumber(args[1]))
            seen('armour', player:SetArmour(49.6), player:GetArmour())
        end)
        Command.Register('spawn', function(_, args)
            assert(Player.Get(tonumber(args[1])):Spawn(Vector4(1, 2, 10, 90)))
        end)
        Command.Register('read', function(_, args)
            seen('read', Player.Get(tonumber(args[1])):GetArmour())
        end)",
    );
    host.console(&format!("armour {}", id.get())).unwrap();
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(
        seen(&mut host),
        [vec![json!("armour"), json!(true), json!(50)]]
    );
    let armour: Vec<Value> = ordered(&orders)
        .into_iter()
        .filter(|event| event.name == romevi_session::order::ARMOUR)
        .map(|event| event.args[0].clone())
        .collect();
    assert_eq!(armour, [json!({"amount": 50})]);
    // The server's damage lowers it, and resources read what it left.
    let harm = crate::world::decisions::Harm {
        victim: id,
        attacker: None,
        killer: None,
        weapon: 0,
        points: 10.0,
        bone: 0,
        cause: None,
        other: id,
    };
    let now = server.shared.moment().now;
    server.shared.world(|world| world.harm(&harm, now));
    host.console(&format!("read {}", id.get())).unwrap();
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(seen(&mut host), [vec![json!("read"), json!(30)]]);
    // A spawn their game confirms gives it the armour again.
    host.in_world(id.get(), true);
    super::tests::run(&mut host, &format!("spawn {}", id.get()));
    let spawn = super::tests::taken(&mut host, id.get(), "spawn")
        .pop()
        .expect("the spawn is sent");
    let token = spawn[0]["token"].as_str().unwrap().to_owned();
    let answer =
        romevi_session::packet::ToServer::Spawned(romevi_session::order::Spawned { token });
    host.push(id.get(), &answer.encode().unwrap()).unwrap();
    let prepared = super::tests::turn(&mut host)
        .into_iter()
        .find_map(|action| match action {
            WorldAction::Enter { prepared, .. } => Some(prepared),
            _ => None,
        })
        .expect("enter the world");
    host.entered(id.get(), &prepared);
    assert_eq!(
        super::tests::taken(&mut host, id.get(), "armour"),
        [vec![json!({"amount": 30})]]
    );
}
