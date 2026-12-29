// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resource a new server starts with (`templates/resources/spawnmanager`), as it is shipped: it spawns
//! who joins, once, and leaves whoever another resource spawns or holds alone.
use super::tests::{Fixture, player, run, taken, tick, turn};
use crate::config::SPAWN_RESOURCE;
use crate::resources::host::Host;
use romevi_session::packet::ToServer;
use serde_json::Value;

/// When other resources have had their time to spawn a player who joined at 0, in milliseconds.
const OTHERS_HAD_THEIR_TIME: u64 = 1_100;
/// Longer than the resource takes to see that a hold is gone, in milliseconds.
const HOLD_SEEN: u64 = 300;
/// Where the other resource of these tests spawns players.
const ELSEWHERE: f64 = 500.0;

/// A host that starts `spawnmanager` and then `mode`, whose script is `other`.
fn host(other: &str) -> (Fixture, Host) {
    let fixture = Fixture::new(other);
    // The folder of the resources is `resources` in a server's.
    for (path, text) in SPAWN_RESOURCE {
        let path = fixture.0.join(path.strip_prefix("resources/").unwrap());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let host = Host::with_starts(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["spawnmanager".into(), "mode".into()],
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    (fixture, host)
}

/// Players `ids` join, and their games reach the server's world.
fn join(host: &mut Host, ids: &[u64]) {
    host.players(ids.iter().map(|id| player(*id)).collect());
    for id in ids {
        host.in_world(*id, true);
    }
    turn(host);
}

/// Player `id`'s game makes the look it was ordered to, and the scripts go on with it at `now`: its
/// model, none when nothing was ordered.
fn dressed(host: &mut Host, id: u64, now: u64) -> Option<Value> {
    let order = taken(host, id, "look").pop()?[0].clone();
    let made = ToServer::LookMade {
        token: u32::try_from(order["token"].as_u64().unwrap()).unwrap(),
        made: true,
        missing: Vec::new(),
        heightless: false,
    };
    host.push(id, &made.encode().unwrap()).unwrap();
    // What waited for the answer goes on in the next step.
    tick(host, now);
    Some(order["model"].clone())
}

/// The places player `id`'s game was ordered to spawn at since the last call: x and y.
fn spawns(host: &mut Host, id: u64) -> Vec<(f64, f64)> {
    let orders = taken(host, id, "spawn");
    let number = |order: &[Value], axis: &str| order[0][axis].as_f64().unwrap();
    orders
        .iter()
        .map(|order| (number(order, "x"), number(order, "y")))
        .collect()
}

#[test]
fn who_joins_gets_a_look_and_is_spawned_once() {
    let (_fixture, mut host) = host("");
    join(&mut host, &[1]);
    assert!(spawns(&mut host, 1).is_empty(), "others go first");
    tick(&mut host, OTHERS_HAD_THEIR_TIME);
    assert!(spawns(&mut host, 1).is_empty(), "their look is made first");
    assert!(dressed(&mut host, 1, OTHERS_HAD_THEIR_TIME).is_some());
    assert_eq!(spawns(&mut host, 1).len(), 1);
    tick(&mut host, OTHERS_HAD_THEIR_TIME * 10);
    assert!(spawns(&mut host, 1).is_empty(), "once");
}

#[test]
fn who_joins_again_is_spawned_again() {
    let (_fixture, mut host) = host("");
    host.connection(1, 1);
    join(&mut host, &[1]);
    tick(&mut host, OTHERS_HAD_THEIR_TIME);
    let first_look = dressed(&mut host, 1, OTHERS_HAD_THEIR_TIME);
    assert!(first_look.is_some());
    assert_eq!(spawns(&mut host, 1).len(), 1);
    // Their game connects anew: the server gives it the look they have, not the list's next one.
    host.connection(1, 2);
    host.in_world(1, true);
    turn(&mut host);
    tick(&mut host, OTHERS_HAD_THEIR_TIME * 2);
    assert_eq!(dressed(&mut host, 1, OTHERS_HAD_THEIR_TIME * 2), first_look);
    assert_eq!(spawns(&mut host, 1).len(), 1);
    // They leave and come back as a new player.
    join(&mut host, &[]);
    join(&mut host, &[2]);
    tick(&mut host, OTHERS_HAD_THEIR_TIME * 3);
    dressed(&mut host, 2, OTHERS_HAD_THEIR_TIME * 3).unwrap();
    assert_eq!(spawns(&mut host, 2).len(), 1);
}

#[test]
fn a_connection_lost_while_joining_leaves_one_spawn() {
    let (_fixture, mut host) = host("");
    host.connection(1, 1);
    join(&mut host, &[1]);
    tick(&mut host, OTHERS_HAD_THEIR_TIME / 2);
    host.connection(1, 2);
    host.in_world(1, true);
    turn(&mut host);
    // Both joins are heard out: that of the lost connection, and the one after it.
    let mut ordered = 0;
    for turns in 1..=4 {
        tick(&mut host, OTHERS_HAD_THEIR_TIME * turns);
        dressed(&mut host, 1, OTHERS_HAD_THEIR_TIME * turns);
        ordered += spawns(&mut host, 1).len();
    }
    assert_eq!(ordered, 1);
}

#[test]
fn two_who_join_at_once_stand_apart_and_look_different() {
    let (_fixture, mut host) = host("");
    join(&mut host, &[1, 2]);
    tick(&mut host, OTHERS_HAD_THEIR_TIME);
    let looks = [1, 2].map(|id| dressed(&mut host, id, OTHERS_HAD_THEIR_TIME).unwrap());
    assert_ne!(looks[0], looks[1]);
    let places = [1, 2].map(|id| spawns(&mut host, id));
    assert!(places.iter().all(|spawns| spawns.len() == 1), "{places:?}");
    assert_ne!(places[0], places[1]);
}

#[test]
fn a_player_another_resource_spawns_is_left_to_it() {
    // At once, and after a wait of its own (a question to a database).
    for wait in ["", "Thread.Wait(500)"] {
        let (_fixture, mut host) = host(&format!(
            "Player.OnJoining(function(player)
                {wait}
                player:Spawn(Vector3({ELSEWHERE:.1}, 0.0, 10.0))
            end)"
        ));
        join(&mut host, &[1]);
        tick(&mut host, OTHERS_HAD_THEIR_TIME / 2);
        tick(&mut host, OTHERS_HAD_THEIR_TIME * 10);
        assert_eq!(
            dressed(&mut host, 1, OTHERS_HAD_THEIR_TIME * 10),
            None,
            "{wait}"
        );
        assert_eq!(spawns(&mut host, 1), [(ELSEWHERE, 0.0)], "{wait}");
    }
}

#[test]
fn a_held_player_is_waited_for_and_spawned_by_one_resource() {
    let (_fixture, mut host) = host(&format!(
        "Player.OnJoining(function(player) player:SetSpawnHold(true) end)
        Command.Register('chosen', function() Player.Get(1):SetSpawnHold(false) end)
        Command.Register('placed', function()
            Player.Get(2):Spawn(Vector3({ELSEWHERE:.1}, 0.0, 10.0))
            Player.Get(2):SetSpawnHold(false)
        end)"
    ));
    join(&mut host, &[1, 2]);
    let held = OTHERS_HAD_THEIR_TIME * 60;
    tick(&mut host, held);
    for id in [1, 2] {
        assert_eq!(dressed(&mut host, id, held), None);
        assert!(spawns(&mut host, id).is_empty(), "held");
    }
    // The other resource only lets go of the first, and spawns the second itself.
    run(&mut host, "chosen");
    run(&mut host, "placed");
    tick(&mut host, held + HOLD_SEEN);
    dressed(&mut host, 1, held + HOLD_SEEN).unwrap();
    assert_eq!(dressed(&mut host, 2, held + HOLD_SEEN), None);
    assert_eq!(spawns(&mut host, 1).len(), 1);
    assert_eq!(spawns(&mut host, 2), [(ELSEWHERE, 0.0)]);
}

#[test]
fn the_switcher_s_first_choice_spawns_once_and_keeps_its_skin() {
    // As the guide of the character switcher has it, with a skin for the choice.
    let (_fixture, mut host) = host(
        "Player.OnJoining(function(player)
            player:SetSpawnHold(true)
            player.CharacterSwitcher:Add({ id = 'maya', name = 'Maya' })
        end)
        Command.Register('choose', function()
            local player = Player.Get(1)
            player:SetSkin({ model = 5 }):Await()
            player.CharacterSwitcher:SetCurrent('maya')
            player:SetSpawnHold(false)
        end)",
    );
    join(&mut host, &[1]);
    tick(&mut host, OTHERS_HAD_THEIR_TIME);
    run(&mut host, "choose");
    assert_eq!(dressed(&mut host, 1, OTHERS_HAD_THEIR_TIME), Some(5.into()));
    tick(&mut host, OTHERS_HAD_THEIR_TIME + HOLD_SEEN);
    assert_eq!(
        dressed(&mut host, 1, OTHERS_HAD_THEIR_TIME + HOLD_SEEN),
        None,
        "their own skin stays"
    );
    assert_eq!(spawns(&mut host, 1).len(), 1);
}

#[test]
fn a_restart_leaves_players_in_the_world_where_they_are() {
    let (_fixture, mut host) = host("");
    join(&mut host, &[1]);
    super::spawned(&host.book, 1);
    host.console("restart spawnmanager").unwrap();
    turn(&mut host);
    tick(&mut host, OTHERS_HAD_THEIR_TIME * 10);
    assert_eq!(dressed(&mut host, 1, OTHERS_HAD_THEIR_TIME * 10), None);
    assert!(spawns(&mut host, 1).is_empty());
}
