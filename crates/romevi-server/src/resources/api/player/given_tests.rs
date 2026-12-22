// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which weapons count as given by the server (`weapons_from_game`) after `player:GiveWeapon` and
//! `player:RemoveWeapon`: a second weapon leaves the first in the wheel, still given, and each is
//! given until it is taken by name or as the one in hand.

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player, seen};
use romevi_natives::joaat;

const RIFLE: &str = "WEAPONSPEC_AUTORIFLE_ASSAULT_DEFAULT";
const PISTOL: &str = "WEAPONSPEC_PISTOL_SERVICE_DEFAULT";

#[test]
fn a_weapon_is_given_until_it_is_taken_the_one_in_the_wheel_too() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let shared = &server.shared;
    // Kept: a member dropped is a connection ended.
    let (member, _) = shared
        .join(&format!("JOIN {} guest p1 -", romevi_session::VERSION))
        .unwrap();
    let id = member.id;
    shared.world(|world| {
        let epoch = world.world_epoch;
        for seat in world.seats.values_mut() {
            (seat.loaded, seat.spawned) = (Some(epoch), true);
        }
    });
    fixture.resource(
        "armoury",
        "script 'server.lua'",
        "Command.Register('give', function(_, args)
            seen('give', Player.Get(tonumber(args[1])):GiveWeapon(args[2]))
        end)
        Command.Register('take', function(_, args)
            seen('take', Player.Get(tonumber(args[1])):RemoveWeapon(args[2]))
        end)",
    );
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["armoury".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    host.players(vec![player(id.get())]);
    let gave = |weapon: &str| shared.world(|world| world.fight_rules.gave(id, joaat(weapon)));
    let mut run = |line: String| host.console(&line).unwrap();
    let one = id.get();
    run(format!("give {} {RIFLE}", one));
    run(format!("give {} {PISTOL}", one));
    assert!(gave(RIFLE) && gave(PISTOL), "the first stays in the wheel");
    // By name, not the one in hand: it is given no longer, and the one in hand stays.
    run(format!("take {} {RIFLE}", one));
    assert!(!gave(RIFLE) && gave(PISTOL));
    run(format!("take {}", one));
    assert!(!gave(PISTOL), "the one in hand, unnamed");
    run(format!("give {} {RIFLE}", one));
    assert!(gave(RIFLE), "given again after it was taken");
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    let answers = seen(&mut host);
    assert!(
        answers.len() == 5 && answers.iter().all(|answer| answer[1] == true),
        "{answers:?}"
    );
}
