// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `player:GetHeldWeapon` and `Player.OnHeldWeaponChanged`: what a resource reads of the weapon
//! in a player's hand, and what the hook hands over.

use std::time::Instant;

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player, seen};
use crate::world::fights::held;
use serde_json::{Value, json};

/// A made-up weapon key, no weapon of the game's: what the test's game reports in hand.
const PISTOL: u32 = 0x0000_1111;

/// A server with no players and no background threads.
fn server() -> crate::Server {
    crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

#[test]
fn the_weapon_in_hand_reads_from_the_world_and_the_hook_hands_over_a_player() {
    let fixture = Fixture::new();
    let server = server();
    let shared = &server.shared;
    // Kept: a member dropped is a connection ended.
    let (member, _) = shared
        .join(&format!("JOIN {} guest p1 -", romevi_session::VERSION))
        .unwrap();
    let one = member.id;
    fixture.resource(
        "hands",
        "scripts = ['server.lua']",
        "Command.Register('read', function(_, args)
            seen('read', Player.Get(tonumber(args[1])):GetHeldWeapon())
        end)
        Player.OnHeldWeaponChanged(function(player, weapon, previous)
            seen('changed', Player.Is(player), player.Id, weapon, previous)
        end)",
    );
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["hands".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    host.players(vec![player(one.get())]);
    let read = format!("read {}", one.get());
    host.console(&read).unwrap();
    let now = Instant::now();
    shared.world(|world| {
        let epoch = world.world_epoch;
        let seat = world.seats.get_mut(&one).unwrap();
        seat.loaded = Some(epoch);
        held::report(&mut seat.held, PISTOL, now);
    });
    host.console(&read).unwrap();
    shared.world(|world| world.seats.get_mut(&one).unwrap().left = Some(now));
    host.console(&read).unwrap();
    let changed = held::held_event(one.get(), None, Some(PISTOL)).unwrap();
    host.lifecycle(&changed, one.get());
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("read"), Value::Null],
            vec![json!("read"), json!(PISTOL)],
            vec![json!("read"), Value::Null],
            vec![
                json!("changed"),
                json!(true),
                json!(one.get()),
                Value::Null,
                json!(PISTOL)
            ],
        ]
    );
}
