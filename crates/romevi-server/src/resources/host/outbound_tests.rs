// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What scripts ask of the world: fight rules and blasts, carried out with the resource's name.

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player, seen_named};
use romevi_session::resource::Event;
use std::path::PathBuf;

#[test]
fn a_resource_s_rules_carry_its_name_and_a_stopping_one_s_are_not_taken() {
    use romevi_script::Blast;
    let fixture = Fixture::new();
    fixture.resource(
        "arena",
        "script 'server.lua'",
        "
        Fight.AddSafeZone('spawn', Vector3(1.0, 2.0, 3.0), 25.0)
        World.SetFireAllowed(false)
        Resource.OnStopping(function(name)
            if name == Resource.Name then
                Fight.AddSafeZone('late', Vector3(1.0, 2.0, 3.0), 25.0)
                World.SetFireAllowed(false)
                World.CreateExplosion(Vector3(1.0, 2.0, 3.0), 2, { scale = 1.0 })
            end
        end)",
    );
    let mut host = fixture.host(&["arena"]);
    let owners =
        |actions: Vec<crate::resources::host::WorldAction>| -> Vec<(String, &'static str)> {
            actions
                .into_iter()
                .filter_map(|action| match action {
                    crate::resources::host::WorldAction::Fight(owner, _) => Some((owner, "fight")),
                    crate::resources::host::WorldAction::Blast(owner, blast) => Some((
                        owner,
                        match blast {
                            Blast::Explode { .. } => "explode",
                            _ => "blast rule",
                        },
                    )),
                    _ => None,
                })
                .collect()
        };
    assert_eq!(
        owners(host.outgoing()),
        [
            ("arena".to_owned(), "fight"),
            ("arena".to_owned(), "blast rule")
        ]
    );
    host.console("stop arena").unwrap();
    // Its rules went with it (`Hub::resource_stopped`); what its stop handler set is not
    // taken, but an order is.
    assert_eq!(owners(host.outgoing()), [("arena".to_owned(), "explode")]);
}

#[test]
fn resources_set_fight_rules_and_hear_of_damage_and_deaths() {
    let fixture = Fixture::new();
    fixture.resource(
        "arena",
        "script 'server.lua'",
        "
        -- Run once the players are here: a team is a player's.
        Command.Register('rules', function()
            Fight.SetWeaponDamage('WEAPONSPEC_TEST', 40)
            Fight.SetWeaponDamage(0x63701876, nil)
            Fight.SetFriendlyFire(false)
            Player.Get(1):SetTeam('blue')
            Fight.AddSafeZone('spawn', Vector3(1.0, 2.0, 3.0), 25.0)
            Fight.RemoveSafeZone('old')
            assert(not pcall(Fight.AddSafeZone, 'bad', Vector3(0, 0, 0), -1))
            assert(not pcall(Fight.SetWeaponDamage, 1, 5000))
        end)
        Player.OnDamaged(function(player, hit)
            seen('hurt', hit.attacker.Id, hit.damage, player:GetHealth())
        end)
        Player.OnDied(function(player, death)
            seen('died', death.killer.Id)
        end)",
    );
    let mut host = fixture.host(&["arena"]);
    host.players(vec![player(1), player(2)]);
    host.console("rules").unwrap();
    let rules: Vec<romevi_script::FightRule> = host
        .outgoing()
        .into_iter()
        .filter_map(|action| match action {
            crate::resources::host::WorldAction::Fight(_, rule) => Some(rule),
            _ => None,
        })
        .collect();
    use romevi_script::FightRule;
    assert_eq!(
        rules,
        [
            FightRule::WeaponDamage {
                weapon: romevi_natives::joaat("WEAPONSPEC_TEST"),
                damage: Some(40.0)
            },
            FightRule::WeaponDamage {
                weapon: 0x6370_1876,
                damage: None
            },
            FightRule::FriendlyFire { enabled: false },
            FightRule::Team {
                player: 1,
                team: Some("blue".into())
            },
            FightRule::SafeZone {
                name: "spawn".into(),
                center: [1.0, 2.0, 3.0],
                radius: Some(25.0)
            },
            FightRule::SafeZone {
                name: "old".into(),
                center: [0.0; 3],
                radius: None
            },
        ]
    );
    // What the referee tells resources reaches their handlers.
    host.lifecycle(
        &Event::new(
            "romevi:playerDamaged",
            vec![serde_json::json!({"attacker": 2, "weapon": 1, "damage": 50.0, "health": 150.0, "bone": 0})],
        )
        .unwrap(),
        1,
    );
    host.lifecycle(
        &Event::new(
            "romevi:playerDied",
            vec![serde_json::json!({"killer": 2, "weapon": 1})],
        )
        .unwrap(),
        1,
    );
    host.outgoing();
    let sent = seen_named(&mut host);
    assert_eq!(
        sent,
        [
            (
                "hurt".to_owned(),
                vec![
                    serde_json::json!(2),
                    serde_json::json!(50.0),
                    serde_json::json!(200.0)
                ]
            ),
            ("died".to_owned(), vec![serde_json::json!(2)]),
        ]
    );
}

#[test]
fn resources_set_blast_rules_make_explosions_and_fires_and_hear_of_them() {
    let fixture = Fixture::new();
    fixture.resource(
        "range",
        "script 'server.lua'",
        "
        -- Run once the players are here: an owner, and who is set alight, are players.
        Command.Register('rules', function()
            World.SetExplosionAllowed(21, false)
            World.SetExplosionAllowed('all', true)
            World.SetExplosionDamage(0, 80, 6)
            World.SetExplosionDamage(0, nil)
            World.SetProjectileAllowed('WEAPONSPEC_TEST', false)
            World.SetProjectileAllowed(0x9C7767FE, true)
            World.SetFireAllowed(false)
            World.AddNoBlastZone('spawn', Vector3(1.0, 2.0, 3.0), 25.0)
            World.RemoveNoBlastZone('old')
            World.CreateExplosion(Vector3(10.0, 20.0, 30.0), 4)
            World.CreateExplosion(Vector3(10.0, 20.0, 30.0), 7, { scale = 0.5, owner = Player.Get(2) })
            World.StartFire(Vector3(5.0, 6.0, 7.0), Player.Get(1))
            Player.Get(2):SetOnFire()
            assert(not pcall(World.SetExplosionAllowed, -1, true))
            assert(not pcall(World.SetExplosionDamage, 'all', 10))
            assert(not pcall(World.SetExplosionDamage, 0, 5000))
            assert(not pcall(World.AddNoBlastZone, 'bad', Vector3(0, 0, 0), -1))
            assert(not pcall(World.CreateExplosion, Vector3(0/0, 0, 0), 4))
            assert(not pcall(World.CreateExplosion, Vector3(0, 0, 0), 4, { scale = 10 }))
            assert(not pcall(World.StartFire, Vector3(1e9, 0, 0)))
        end)
        World.OnExplosion(function(e)
            seen('boom', e.type, e.position.x, e.owner.Id, e.projectile)
        end)
        World.OnProjectile(function(player, p)
            seen('launched', p.weapon, p.velocity.x)
        end)
        World.OnFire(function(f)
            seen('burning', f.player.Id)
        end)
        Player.OnDamaged(function(player, hit)
            seen('hurt', hit.cause, hit.attacker)
        end)",
    );
    let mut host = fixture.host(&["range"]);
    host.players(vec![player(1), player(2)]);
    // Who is set alight is in the world.
    crate::resources::api::player::spawned(&host.book, 2);
    host.console("rules").unwrap();
    let blasts: Vec<romevi_script::Blast> = host
        .outgoing()
        .into_iter()
        .filter_map(|action| match action {
            crate::resources::host::WorldAction::Blast(_, blast) => Some(blast),
            _ => None,
        })
        .collect();
    use romevi_script::Blast;
    assert_eq!(
        blasts,
        [
            Blast::ExplosionAllowed {
                kind: Some(21),
                allowed: false
            },
            Blast::ExplosionAllowed {
                kind: None,
                allowed: true
            },
            Blast::ExplosionDamage {
                kind: 0,
                damage: Some(80.0),
                radius: Some(6.0)
            },
            Blast::ExplosionDamage {
                kind: 0,
                damage: None,
                radius: None
            },
            Blast::ProjectileAllowed {
                weapon: Some(romevi_natives::joaat("WEAPONSPEC_TEST")),
                allowed: false
            },
            Blast::ProjectileAllowed {
                weapon: Some(0x9C77_67FE),
                allowed: true
            },
            Blast::FireAllowed { allowed: false },
            Blast::Zone {
                name: "spawn".into(),
                center: [1.0, 2.0, 3.0],
                radius: Some(25.0)
            },
            Blast::Zone {
                name: "old".into(),
                center: [0.0; 3],
                radius: None
            },
            Blast::Explode {
                at: [10.0, 20.0, 30.0],
                kind: 4,
                scale: 1.0,
                owner: None
            },
            Blast::Explode {
                at: [10.0, 20.0, 30.0],
                kind: 7,
                scale: 0.5,
                owner: Some(2)
            },
            Blast::Ignite {
                at: [5.0, 6.0, 7.0],
                owner: Some(1),
                player: None
            },
            Blast::Ignite {
                at: [0.0; 3],
                owner: None,
                player: Some(2)
            },
        ]
    );
    // What the blast referee tells resources reaches their handlers.
    let tell = |host: &mut Host, name: &str, body: serde_json::Value| {
        host.lifecycle(&Event::new(name, vec![body]).unwrap(), 1);
    };
    tell(
        &mut host,
        "romevi:explosion",
        serde_json::json!({"type": 4, "x": 16.5, "y": 0.0, "z": 0.0, "scale": 1.0,
            "owner": 1, "weapon": 0, "projectile": true, "vehicle": null}),
    );
    tell(
        &mut host,
        "romevi:projectile",
        serde_json::json!({"id": 3, "weapon": 7, "x": 0.0, "y": 0.0, "z": 1.0,
            "vx": 40.0, "vy": 0.0, "vz": 0.0}),
    );
    tell(
        &mut host,
        "romevi:fire",
        serde_json::json!({"x": 0.0, "y": 0.0, "z": 0.0, "owner": null, "player": 2,
            "vehicle": null, "weapon": 0}),
    );
    tell(
        &mut host,
        "romevi:playerDamaged",
        serde_json::json!({"attacker": null, "weapon": 0, "damage": 10.0, "health": 190.0,
            "bone": 0, "cause": "fire"}),
    );
    host.outgoing();
    let sent = seen_named(&mut host);
    use serde_json::json;
    assert_eq!(
        sent,
        [
            (
                "boom".to_owned(),
                vec![json!(4), json!(16.5), json!(1), json!(true)]
            ),
            ("launched".to_owned(), vec![json!(7), json!(40.0)]),
            ("burning".to_owned(), vec![json!(2)]),
            ("hurt".to_owned(), vec![json!("fire"), json!(null)]),
        ]
    );
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}

/// The fight example (`examples/resources/[examples]/arena`) starts as it is: it sets its rules,
/// puts each player on a team and spawns them, and brings the dead back.
#[test]
fn the_arena_example_sets_its_rules_and_spawns_teams() {
    let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/resources");
    let fixture = Fixture::new();
    let mut host = Host::with_starts(
        examples,
        fixture.0.join("framework.sqlite"),
        vec!["arena".into()],
    )
    .unwrap();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    host.players(vec![player(1), player(2)]);
    let actions = host.outgoing();
    // Its blast rules: no explosion, launch or fire at either spawn, weaker grenades, no tear
    // gas.
    use romevi_script::Blast;
    let blasts: Vec<&Blast> = actions
        .iter()
        .filter_map(|action| match action {
            crate::resources::host::WorldAction::Blast(_, blast) => Some(blast),
            _ => None,
        })
        .collect();
    assert_eq!(
        blasts
            .iter()
            .filter(|blast| matches!(
                blast,
                Blast::Zone {
                    radius: Some(_),
                    ..
                }
            ))
            .count(),
        2
    );
    assert!(blasts.contains(&&Blast::ExplosionDamage {
        kind: 0,
        damage: Some(80.0),
        radius: Some(6.0)
    }));
    assert!(blasts.contains(&&Blast::ExplosionAllowed {
        kind: Some(21),
        allowed: false
    }));
    let rules: Vec<&romevi_script::FightRule> = actions
        .iter()
        .filter_map(|action| match action {
            crate::resources::host::WorldAction::Fight(_, rule) => Some(rule),
            _ => None,
        })
        .collect();
    use romevi_script::FightRule;
    assert!(rules.contains(&&FightRule::FriendlyFire { enabled: false }));
    assert_eq!(
        rules
            .iter()
            .filter(|rule| matches!(rule, FightRule::SafeZone { .. }))
            .count(),
        2
    );
    // One on each team.
    let teams: Vec<_> = rules
        .iter()
        .filter_map(|rule| match rule {
            FightRule::Team { team, .. } => team.clone(),
            _ => None,
        })
        .collect();
    assert_eq!(teams.len(), 2);
    assert_ne!(teams[0], teams[1]);
    // Their spawns go to their games once these are in free roam.
    for id in [1, 2] {
        host.in_world(id, true);
    }
    for id in [1, 2] {
        assert!(
            host.queues[&id]
                .iter()
                .any(|order| order.name() == romevi_session::order::SPAWN)
        );
    }
    // A death is answered with a respawn, after the wait.
    host.queues.get_mut(&1).unwrap().clear();
    host.lifecycle(
        &Event::new(
            "romevi:playerDied",
            vec![serde_json::json!({"killer": 2, "weapon": 0})],
        )
        .unwrap(),
        1,
    );
    host.runtime.tick(
        std::time::Duration::from_secs(60),
        std::time::Duration::from_millis(5),
    );
    host.outgoing();
    assert!(
        host.queues[&1]
            .iter()
            .any(|order| order.name() == romevi_session::order::SPAWN)
    );
    // Two minutes in, an air strike: a rocket of nobody's in the middle of the arena.
    host.runtime.tick(
        std::time::Duration::from_secs(121),
        std::time::Duration::from_millis(5),
    );
    let strikes: Vec<Blast> = host
        .outgoing()
        .into_iter()
        .filter_map(|action| match action {
            crate::resources::host::WorldAction::Blast(_, blast @ Blast::Explode { .. }) => {
                Some(blast)
            }
            _ => None,
        })
        .collect();
    assert!(
        matches!(
            strikes.as_slice(),
            [Blast::Explode { kind: 4, owner: None, at, .. }]
                if (at[0] + 990.0).abs() <= 30.0 && (at[1] + 2690.0).abs() <= 30.0
        ),
        "{strikes:?}"
    );
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}
