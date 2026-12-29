// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Deaths and players who left: a death reported after its killer left still names them, and
//! leaving is never a death (the fixture in `tests.rs`).
use super::tests::{Fixture, player, run, seen, turn};
use romevi_session::resource::Event;
use serde_json::{Value, json};

/// A death credited to player `killer`, as the world tells the resources.
fn died(killer: u64) -> Event {
    Event::new(
        crate::world::fights::orders::PLAYER_DIED,
        vec![json!({"killer": killer, "weapon": 7, "bone": 0, "part": null})],
    )
    .unwrap()
}

#[test]
fn a_death_reported_after_its_killer_left_names_them_as_a_player_who_left() {
    let fixture = Fixture::new(
        r#"
        local kept = {}
        Command.Register('keep', function() kept[1] = Player.Get(3) end)
        Player.OnDied(function(player, death)
            local killer = death.killer
            seen('died', player.Id, killer and killer.Id, killer and killer.Name,
                killer and killer.Account, killer and killer:IsConnected(),
                killer ~= nil and killer == kept[1], Player.Get(3) == nil)
        end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2), player(3)]);
    turn(&mut host);
    run(&mut host, "keep");
    // Player 3 hit player 2 and left; player 2's death is reported after.
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    host.lifecycle(&died(3), 2);
    turn(&mut host);
    // A killer still here, and one no record names (never seen): as before.
    host.lifecycle(&died(1), 2);
    host.lifecycle(&died(99), 2);
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [
            vec![
                json!("died"),
                json!(2),
                json!(3),
                json!("p3"),
                json!("account:acc3"),
                json!(false),
                json!(true),
                json!(true),
            ],
            vec![
                json!("died"),
                json!(2),
                json!(1),
                json!("p1"),
                json!("account:acc1"),
                json!(true),
                json!(false),
                json!(true),
            ],
            vec![
                json!("died"),
                json!(2),
                Value::Null,
                Value::Null,
                Value::Null,
                Value::Null,
                json!(false),
                json!(true),
            ],
        ]
    );
}

#[test]
fn a_killer_who_left_is_named_to_a_resource_that_never_saw_them() {
    let fixture = Fixture::new(
        r#"
        Player.OnDied(function(player, death)
            seen('died', player.Id, death.killer.Id, death.killer.Name, tostring(death.killer))
        end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(2), player(3)]);
    host.players(vec![player(2)]);
    turn(&mut host);
    host.lifecycle(&died(3), 2);
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [vec![
            json!("died"),
            json!(2),
            json!(3),
            json!("p3"),
            json!("Player 3 (p3)"),
        ]]
    );
}

#[test]
fn leaving_the_server_is_never_a_death() {
    let fixture = Fixture::new(
        r#"
        Player.OnDied(function(player) seen('died', player.Id) end)
        Player.OnLeft(function(player, reason) seen('left', player.Id, reason) end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    // Hurt, then gone: only the leaving is heard, never a death.
    crate::resources::api::player::damage_asked(
        &mut host.runtime,
        2,
        json!({"attacker": 1, "weapon": 7, "damage": 150.0, "health": 50.0, "bone": 0}),
    );
    host.players(vec![player(1)]);
    turn(&mut host);
    host.players(Vec::new());
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("left"), json!(2), json!("disconnected")],
            vec![json!("left"), json!(1), json!("disconnected")],
        ]
    );
}

/// The resources hear why a seat ended; a removal the server ordered counts before it.
#[test]
fn the_reason_a_player_left_is_what_ended_their_seat() {
    use crate::world::departures::{Departure, Way};
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 8,
        key: String::new(),
    })
    .unwrap();
    let fixture = Fixture::new(
        r#"
        Player.OnLeft(function(player, reason) seen('left', player.Id, reason) end)
        Command.Register('boot', function() Player.Get(4):Kick('Bye.') end)
        "#,
    );
    let mut host = fixture.host(Some(std::sync::Arc::downgrade(&server.shared)));
    host.players((1..=4).map(player).collect());
    host.connection(4, 14);
    turn(&mut host);
    run(&mut host, "boot");
    server.shared.world(|world| {
        for (id, departure) in [
            (1, Departure::Left(Way::Quit)),
            (2, Departure::Crashed(Some(1))),
            (4, Departure::Left(Way::Out)),
        ] {
            world
                .departures
                .unheard
                .insert(romevi_session::PlayerId::new(id), departure);
        }
    });
    host.players(Vec::new());
    turn(&mut host);
    let reasons = ["left", "crashed", "disconnected", "kicked"];
    let expected: Vec<_> = (1..=4)
        .zip(reasons)
        .map(|(id, reason)| vec![json!("left"), json!(id), json!(reason)])
        .collect();
    assert_eq!(seen(&mut host), expected);
}

/// An event the world tells the resources about a ped, by its name.
fn about_ped(name: &str, body: Value) -> Event {
    Event::new(name, vec![body]).unwrap()
}

#[test]
fn a_ped_hurt_and_killed_by_a_player_who_left_names_them_and_so_does_a_hurt_player() {
    let fixture = Fixture::new(
        r#"
        local kept = {}
        Command.Register('keep', function() kept[1] = Player.Get(3) end)
        local function who(hook, someone)
            seen(hook, someone and someone.Id, someone and someone.Name,
                someone and someone.Account, someone and someone:IsConnected(),
                someone ~= nil and someone == kept[1])
        end
        Ped.OnDamaged(function(ped, hit) who('ped hurt', hit.attacker) end)
        Ped.OnDied(function(ped, death) who('ped died', death.killer) end)
        Player.OnDamaged(function(player, hit) who('player hurt', hit.attacker) end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2), player(3)]);
    turn(&mut host);
    run(&mut host, "keep");
    let mut hooks = crate::resources::hooks::EntityHooks::default();
    let ped = 1_048_577;
    let created = about_ped(
        crate::world::vehicles::CREATED,
        json!({"entity": ped, "kind": "ped", "model": 7}),
    );
    hooks.told(&mut host.runtime, None, &created, 0);
    // Player 3 shot the ped and player 2, and left before the hits were told.
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    let hit = json!({"ped": ped, "attacker": 3, "weapon": 7, "damage": 10.0, "health": 90.0});
    let damaged = about_ped(crate::world::peds::PED_DAMAGED, hit);
    hooks.told(&mut host.runtime, None, &damaged, 0);
    let death = json!({"ped": ped, "killer": 3, "weapon": 7, "bone": 0});
    let died = about_ped(crate::world::peds::PED_DIED, death);
    hooks.told(&mut host.runtime, None, &died, 0);
    crate::resources::api::player::damage_asked(
        &mut host.runtime,
        2,
        json!({"attacker": 3, "weapon": 7, "damage": 10.0, "health": 90.0, "bone": 0}),
    );
    // Someone no record names is nobody, as before.
    let unknown = json!({"ped": ped, "killer": 99, "weapon": 7, "bone": 0});
    hooks.told(
        &mut host.runtime,
        None,
        &about_ped(crate::world::peds::PED_DIED, unknown),
        0,
    );
    turn(&mut host);
    let named = |hook: &str| {
        vec![
            json!(hook),
            json!(3),
            json!("p3"),
            json!("account:acc3"),
            json!(false),
            json!(true),
        ]
    };
    let nobody = vec![
        json!("ped died"),
        Value::Null,
        Value::Null,
        Value::Null,
        Value::Null,
        json!(false),
    ];
    assert_eq!(
        seen(&mut host),
        [
            named("ped hurt"),
            named("ped died"),
            named("player hurt"),
            nobody
        ]
    );
}
