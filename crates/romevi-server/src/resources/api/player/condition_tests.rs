// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `player:SetInvincible`, `IsInvincible`, `SetFrozen` and `IsFrozen`: one value per player that
//! every resource reads, ordered to their game, gone with them.

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player, seen};
use romevi_session::order::CONDITION;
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

/// The `condition` orders that reached the player's push stream, by their flags.
fn conditions(orders: &crate::resources::push_queue::PushReceiver) -> Vec<u64> {
    let ordered: Vec<Event> = orders
        .try_iter()
        .flat_map(|outgoing| match outgoing {
            crate::resources::Outgoing::Packets(bytes) => crate::heard::orders_in(&bytes),
            crate::resources::Outgoing::World | crate::resources::Outgoing::Unlocks => Vec::new(),
        })
        .collect();
    ordered
        .iter()
        .filter(|event| event.name == CONDITION)
        .filter_map(|event| event.args[0]["flags"].as_u64())
        .collect()
}

#[test]
fn the_condition_is_one_value_every_resource_reads_and_their_game_is_ordered_it() {
    let fixture = Fixture::new();
    let server = server();
    let shared = &server.shared;
    let (member, _) = shared
        .join(&format!("JOIN {} guest p1 -", romevi_session::VERSION))
        .unwrap();
    let id = member.id;
    let (stream, orders) = crate::resources::push_queue::channel();
    shared
        .streams
        .lock()
        .unwrap()
        .insert(id, (member.connection, stream));
    fixture.resource(
        "zone",
        "scripts = ['server.lua']",
        "Command.Register('set', function(_, args)
            local target = Player.Get(tonumber(args[1]))
            seen('inv', target:SetInvincible(true))
            seen('frozen', target:SetFrozen(args[2] == 'on'))
        end)",
    );
    fixture.resource(
        "admin",
        "scripts = ['server.lua']",
        "Command.Register('read', function(_, args)
            local target = Player.Get(tonumber(args[1]))
            seen('read', target:IsInvincible(), target:IsFrozen())
        end)
        Command.Register('off', function(_, args)
            seen('off', Player.Get(tonumber(args[1])):SetInvincible(false))
        end)",
    );
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["zone".into(), "admin".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    host.players(vec![player(id.get())]);
    for command in ["read", "set", "read", "off", "read"] {
        host.console(&format!("{command} {} on", id.get())).unwrap();
    }
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    // Each resource's lines in its own order (the two resources' prints are not interleaved).
    let (zone, admin): (Vec<_>, Vec<_>) = seen(&mut host)
        .into_iter()
        .partition(|line| line[0] == "inv" || line[0] == "frozen");
    assert_eq!(
        zone,
        [
            vec![json!("inv"), json!(true), Value::Null],
            vec![json!("frozen"), json!(true), Value::Null],
        ]
    );
    assert_eq!(
        admin,
        [
            vec![json!("read"), json!(false), json!(false)],
            vec![json!("read"), json!(true), json!(true)],
            // The other resource's call wins: the last one counts, whoever made it.
            vec![json!("off"), json!(true), Value::Null],
            vec![json!("read"), json!(false), json!(true)],
        ]
    );
    // Their game heard each change: invincible, then frozen too, then frozen alone.
    assert_eq!(conditions(&orders), [1, 3, 2]);
}

#[test]
fn a_player_not_seated_is_gone_and_reads_as_neither_and_a_wrong_argument_raises() {
    let fixture = Fixture::new();
    let server = server();
    fixture.resource(
        "zone",
        "scripts = ['server.lua']",
        "local kept
        Command.Register('keep', function(_, args) kept = Player.Get(tonumber(args[1])) end)
        Command.Register('try', function()
            seen('try', kept:SetFrozen(true))
            seen('read', kept:IsFrozen(), kept:IsInvincible())
        end)
        Command.Register('wrong', function() kept:SetInvincible('yes') end)",
    );
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["zone".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    host.players(vec![player(7)]);
    host.console("keep 7").unwrap();
    // Listed to the resources, but holding no seat on this server: gone.
    host.console("try").unwrap();
    // Left: the object finds nothing.
    host.players(Vec::new());
    host.console("try").unwrap();
    assert!(host.console("wrong").is_err());
    host.outgoing();
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("try"), json!(false), json!("gone")],
            vec![json!("read"), json!(false), json!(false)],
            vec![json!("try"), json!(false), json!("gone")],
            vec![json!("read"), json!(false), json!(false)],
        ]
    );
}

#[test]
fn cuffs_are_each_resource_s_ask_and_a_stop_takes_its_own_off() {
    let fixture = Fixture::new();
    let server = server();
    let shared = &server.shared;
    let (member, _) = shared
        .join(&format!("JOIN {} guest p1 -", romevi_session::VERSION))
        .unwrap();
    let id = member.id;
    let (stream, orders) = crate::resources::push_queue::channel();
    shared
        .streams
        .lock()
        .unwrap()
        .insert(id, (member.connection, stream));
    let cuffing = "Command.Register('cuff', function(_, args)
            local target = Player.Get(tonumber(args[1]))
            seen('cuff', target:SetCuffed(args[2] == 'on'))
            seen('read', target:IsCuffed())
        end)";
    fixture.resource("police", "scripts = ['server.lua']", cuffing);
    fixture.resource(
        "jail",
        "scripts = ['server.lua']",
        &cuffing.replacen("'cuff'", "'lock'", 1),
    );
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["police".into(), "jail".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    host.players(vec![player(id.get())]);
    let player_id = id.get();
    host.console(&format!("cuff {player_id} on")).unwrap();
    host.console(&format!("lock {player_id} on")).unwrap();
    host.console(&format!("cuff {player_id} off")).unwrap();
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    // Every call answered, and the jail's cuffs keep them cuffed after the police's come off.
    let cuffed_line = vec![json!("cuff"), json!(true), Value::Null];
    let read_line = vec![json!("read"), json!(true)];
    let lines = seen(&mut host);
    assert_eq!(lines.len(), 6);
    for pair in lines.chunks(2) {
        assert_eq!(pair, [cuffed_line.clone(), read_line.clone()]);
    }
    let cuffed = u64::from(romevi_session::entity::player_flag::CUFFED);
    assert_eq!(conditions(&orders), [cuffed]);
    // The jail stops: its cuffs come off.
    host.console("stop jail").unwrap();
    assert!(!shared.world(|world| world.player_cuffed(id)));
    assert_eq!(conditions(&orders), [0]);
    // A resource that cuffs them while it starts and then fails takes its cuffs off too.
    fixture.resource(
        "broken",
        "scripts = ['server.lua']",
        &format!("Player.Get({player_id}):SetCuffed(true) error('broken on purpose')"),
    );
    let _ = host.console("start broken");
    assert!(!host.running_names().iter().any(|name| name == "broken"));
    assert!(!shared.world(|world| world.player_cuffed(id)));
    assert_eq!(conditions(&orders), [cuffed, 0]);
}

#[test]
fn cuffs_on_a_player_who_left_are_gone_and_a_wrong_argument_raises() {
    let fixture = Fixture::new();
    let server = server();
    fixture.resource(
        "police",
        "scripts = ['server.lua']",
        "local kept
        Command.Register('keep', function(_, args) kept = Player.Get(tonumber(args[1])) end)
        Command.Register('try', function()
            local ok, why = kept:SetCuffed(true)
            seen('try', ok, why, kept:IsCuffed())
        end)
        Command.Register('wrong', function() kept:SetCuffed('yes') end)
        Command.Register('none', function() kept:SetCuffed() end)",
    );
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["police".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    host.players(vec![player(7)]);
    host.console("keep 7").unwrap();
    host.console("try").unwrap();
    host.players(Vec::new());
    host.console("try").unwrap();
    assert!(host.console("wrong").is_err());
    assert!(host.console("none").is_err());
    host.outgoing();
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("try"), json!(false), json!("gone"), json!(false)],
            vec![json!("try"), json!(false), json!("gone"), json!(false)],
        ]
    );
}
