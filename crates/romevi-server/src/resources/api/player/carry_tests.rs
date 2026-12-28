// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `player:Carry`, `Drop`, `GetCarrier`, `GetCarried` and the hooks `Player.OnCarried` and
//! `Player.OnCarryEnded`, as a resource uses them on a server with two games in its world.

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player, seen};
use romevi_session::PlayerId;
use romevi_session::resource::Event;
use serde_json::{Value, json};

/// Player `requester`'s game reports them at `at`.
fn report(shared: &crate::app::Hub, requester: &crate::app::Requester, at: [f32; 3]) {
    let pose = romevi_session::Transform::new(at, 0.0).unwrap();
    let sync = romevi_session::state::Sync {
        epoch: 0,
        sequence: 1,
        ack: 0,
        base: 0,
        sample: Some(romevi_session::state::Packed::pack(pose)),
        reports: Vec::new(),
    }
    .encode(None);
    shared.sync(requester, &sync).unwrap();
}

/// A game that joined, reached free roam and reported its player at `at`: the player's id, and
/// the seat, held while it lives.
fn joined<'a>(
    shared: &'a crate::app::Hub,
    name: &str,
    at: [f32; 3],
) -> (PlayerId, impl Sized + 'a) {
    let line = format!("JOIN {} guest {name} -", romevi_session::VERSION);
    let (member, _) = shared.join(&line).unwrap();
    shared.request(&member, "LOADED 0 free-roam").unwrap();
    let requester = crate::app::Requester {
        id: member.id,
        connection: member.connection,
    };
    report(shared, &requester, at);
    (member.id, member)
}

const SCRIPT: &str = "
Command.Register('carry', function(_, args)
    local carrier, carried = Player.Get(tonumber(args[1])), Player.Get(tonumber(args[2]))
    seen('carry', carrier:Carry(carried))
    seen('carrier', carried:GetCarrier() and carried:GetCarrier().Id, carrier:GetCarried() and carrier:GetCarried().Id)
end)
Command.Register('drop', function(_, args)
    seen('drop', Player.Get(tonumber(args[1])):Drop())
end)
Player.OnCarried(function(carrier, carried) seen('carried', carrier.Id, carried.Id) end)
Player.OnCarryEnded(function(carrier, carried, reason)
    seen('dropped', carrier.Name, carried.Id, reason)
end)
";

#[test]
fn a_resource_carries_a_player_near_drops_them_and_hears_both() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let shared = &server.shared;
    let (one, _seat_one) = joined(shared, "p1", [1.0, 2.0, 3.0]);
    let (two, _seat_two) = joined(shared, "p2", [2.0, 2.0, 3.0]);
    fixture.resource("rescue", "scripts = ['server.lua']", SCRIPT);
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["rescue".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    let (a, b) = (one.get(), two.get());
    host.players(vec![player(a), player(b)]);
    host.console(&format!("carry {a} {b}")).unwrap();
    host.console(&format!("carry {b} {a}")).unwrap();
    host.console(&format!("drop {b}")).unwrap();
    host.console(&format!("drop {b}")).unwrap();
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("carry"), json!(true)],
            vec![json!("carrier"), json!(a), json!(b)],
            // The other way round: the carried player carries nobody, nobody carries the carrier.
            vec![json!("carry"), json!(false), json!("taken")],
            vec![json!("carrier"), Value::Null, Value::Null],
            vec![json!("drop"), json!(true)],
            vec![json!("drop"), json!(false)],
        ]
    );
    assert_eq!(shared.world(|world| world.carry_of(PlayerId::new(a))), None);
}

#[test]
fn the_hooks_name_both_players_also_once_the_carrier_left() {
    let fixture = Fixture::new();
    fixture.resource("rescue", "scripts = ['server.lua']", SCRIPT);
    let mut host = Host::with_starts(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["rescue".into()],
    )
    .unwrap();
    host.players(vec![player(2)]);
    let carried = Event::new(
        crate::world::carries::CARRY_STARTED,
        vec![json!(1), json!(2)],
    );
    // Player 1 is not listed: the carry's start is not heard without them.
    host.lifecycle(&carried.unwrap(), 1);
    let party = |id: u64, name: &str| json!({ "id": id, "name": name, "account": Value::Null });
    let dropped = Event::new(
        crate::world::carries::CARRY_ENDED,
        vec![party(1, "gone carrier"), party(2, "p2"), json!("left")],
    );
    host.lifecycle(&dropped.unwrap(), 1);
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(
        seen(&mut host),
        [vec![
            json!("dropped"),
            json!("gone carrier"),
            json!(2),
            json!("left")
        ]]
    );
}
