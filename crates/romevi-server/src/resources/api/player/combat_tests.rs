// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Player`'s health, `Fight` and `World` as resources use them: hurt and killed players, fight
//! rules and teams, blasts (the fixture in `tests.rs`).
use super::tests::{Fixture, player, run, seen, tick, turn};
use crate::resources::host::{Host, WorldAction};
use crate::world::fights::Rules;
use romevi_natives::joaat;
use romevi_script::FightRule;
use romevi_session::PlayerId;
use romevi_session::resource::Event;
use serde_json::{Value, json};

#[test]
fn players_are_hurt_and_killed() {
    let fixture = Fixture::new(
        r#"
        Player.OnDamaged(function(player, hit)
            seen('hurt', player.Id, hit.attacker and hit.attacker.Id, hit.weapon, hit.damage,
                hit.health, hit.bone, hit.part, hit.cause, hit.armourDamage, hit.armour)
        end)
        Player.OnDied(function(player, death)
            Thread.Wait(1)
            seen('died', player.Id, death.killer and death.killer.Id, death.weapon, death.bone,
                death.part)
        end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2), player(3)]);
    turn(&mut host);
    crate::resources::api::player::damage_asked(
        &mut host.runtime,
        2,
        json!({"attacker": 3, "weapon": 7, "damage": 50.0, "health": 150.0,
                "armourDamage": 20.0, "armour": 0.0, "bone": 31086, "part": "head"}),
    );
    crate::resources::api::player::damage_asked(
        &mut host.runtime,
        2,
        json!({"attacker": null, "weapon": 0, "damage": 10.0, "health": 140.0,
                "bone": 0, "part": null, "cause": "fire"}),
    );
    host.lifecycle(
        &Event::new(
            "romevi:playerDied",
            vec![json!({"killer": 3, "weapon": 7, "bone": 31086, "part": "head"})],
        )
        .unwrap(),
        2,
    );
    turn(&mut host);
    tick(&mut host, 5);
    assert_eq!(
        seen(&mut host),
        [
            vec![
                json!("hurt"),
                json!(2),
                json!(3),
                json!(7),
                json!(50.0),
                json!(150.0),
                json!(31086),
                json!("head"),
                Value::Null,
                json!(20.0),
                json!(0.0),
            ],
            vec![
                json!("hurt"),
                json!(2),
                Value::Null,
                json!(0),
                json!(10.0),
                json!(140.0),
                json!(0),
                Value::Null,
                json!("fire"),
                json!(0),
                json!(0),
            ],
            vec![
                json!("died"),
                json!(2),
                json!(3),
                json!(7),
                json!(31086),
                json!("head"),
            ],
        ]
    );
}

#[test]
fn fight_rules_and_teams_reach_the_referee() {
    let fixture = Fixture::new(
        r#"
        Command.Register('rules', function()
            assert(Fight.SetWeaponDamage('WEAPONSPEC_TEST', 40))
            assert(Fight.SetWeaponDamage(0x63701876))
            assert(Fight.SetFriendlyFire(false))
            local two = Player.Get(2)
            assert(two:SetTeam('blue') and two:GetTeam() == 'blue')
            assert(Player.Get(3):GetTeam() == nil)
            for _, call in ipairs({
                function() Fight.SetWeaponDamage(1, 5000) end,
                function() Fight.SetFriendlyFire('no') end,
                function() two:SetTeam(('x'):rep(65)) end,
            }) do
                assert(not pcall(call))
            end
            seen('set')
        end)
        Command.Register('team', function() seen('team', Player.Get(2):GetTeam()) end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2), player(3)]);
    turn(&mut host);
    let rules: Vec<FightRule> = run(&mut host, "rules")
        .into_iter()
        .filter_map(|action| match action {
            WorldAction::Fight(resource, rule) => {
                assert_eq!(resource, "mode");
                Some(rule)
            }
            _ => None,
        })
        .collect();
    assert_eq!(seen(&mut host), [vec![json!("set")]]);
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
                player: 2,
                team: Some("blue".into())
            },
        ]
    );
    // The old global changes the same team.
    host.console("stop mode").unwrap();
    host.console("start mode").unwrap();
    host.players(vec![]);
    host.players(vec![player(1), player(2), player(3)]);
    turn(&mut host);
    run(&mut host, "team");
    assert_eq!(
        seen(&mut host),
        [vec![json!("team"), Value::Null]],
        "a stopped resource's teams go"
    );
}

#[test]
fn world_rules_and_orders_reach_the_blast_referee_and_resources_hear_of_blasts() {
    use romevi_script::Blast;
    let fixture = Fixture::new(
        r#"
        World.OnExplosion(function(e)
            seen('boom', e.type, e.position.x, e.scale, e.owner and e.owner.Id, e.weapon,
                e.projectile, e.vehicle, e.reporter and e.reporter.Id)
        end)
        World.OnProjectile(function(player, p)
            seen('launched', player.Id, p.id, p.weapon, p.position.z, p.velocity.x)
        end)
        World.OnFire(function(f)
            Thread.Wait(1)
            seen('burning', f.position.y, f.owner, f.player and f.player.Id, f.weapon,
                f.reporter and f.reporter.Id)
        end)
        Command.Register('rules', function()
            local two = Player.Get(2)
            assert(World.SetExplosionAllowed(21, false))
            assert(World.SetExplosionAllowed('all', true))
            assert(World.SetExplosionDamage(0, 80, 6))
            assert(World.SetExplosionDamage(0))
            assert(World.SetProjectileAllowed('WEAPONSPEC_TEST', false))
            assert(World.SetProjectileAllowed('all', true))
            assert(World.SetFireAllowed(false))
            assert(World.AddNoBlastZone('spawn', { x = 1, y = 2, z = 3 }, 25))
            assert(World.RemoveNoBlastZone('spawn') and not World.RemoveNoBlastZone('old'))
            assert(World.CreateExplosion(Vector3(10, 20, 30), 4))
            assert(World.CreateExplosion(Vector3(10, 20, 30), 7, { scale = 0.5, owner = two }))
            assert(World.StartFire(Vector3(5, 6, 7), 2))
            for _, call in ipairs({
                function() World.SetExplosionAllowed(-1, true) end,
                function() World.SetExplosionDamage('all', 10) end,
                function() World.SetExplosionDamage(0, 5000) end,
                function() World.AddNoBlastZone('bad', Vector3(0, 0, 0), -1) end,
                function() World.CreateExplosion(Vector3(0 / 0, 0, 0), 4) end,
                function() World.CreateExplosion(Vector3(0, 0, 0), 4, { scale = 10 }) end,
                function() World.CreateExplosion(Vector3(0, 0, 0), 4, { size = 1 }) end,
                function() World.StartFire(Vector3(1e9, 0, 0)) end,
                function() World.StartFire(Vector3(0, 0, 0), 'me') end,
            }) do
                assert(not pcall(call))
            end
            seen('set')
        end)
        Command.Register('burn', function()
            local two = Player.Get(2)
            local ok, why = two:SetOnFire(Player.Get(3))
            assert(not ok and why == 'not-spawned', tostring(why))
            seen('burned')
        end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2), player(3)]);
    turn(&mut host);
    let blasts: Vec<Blast> = run(&mut host, "rules")
        .into_iter()
        .filter_map(|action| match action {
            WorldAction::Blast(_, blast) => Some(blast),
            _ => None,
        })
        .collect();
    assert_eq!(seen(&mut host), [vec![json!("set")]]);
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
                weapon: None,
                allowed: true
            },
            Blast::FireAllowed { allowed: false },
            Blast::Zone {
                name: "spawn".into(),
                center: [1.0, 2.0, 3.0],
                radius: Some(25.0)
            },
            Blast::Zone {
                name: "spawn".into(),
                center: [0.0; 3],
                radius: None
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
                owner: Some(2),
                player: None
            },
        ]
    );
    run(&mut host, "burn");
    assert_eq!(seen(&mut host), [vec![json!("burned")]]);

    let tell = |host: &mut Host, name: &str, body: Value, source: u64| {
        host.lifecycle(&Event::new(name, vec![body]).unwrap(), source);
    };
    tell(
        &mut host,
        "romevi:explosion",
        json!({"type": 4, "x": 16.5, "y": 0.0, "z": 0.0, "scale": 1.0,
            "owner": 2, "weapon": 0, "projectile": true, "vehicle": null}),
        3,
    );
    tell(
        &mut host,
        "romevi:explosion",
        json!({"type": 7, "x": 1.0, "y": 0.0, "z": 0.0, "scale": 0.5,
            "owner": null, "weapon": 0, "projectile": false, "vehicle": null}),
        0,
    );
    tell(
        &mut host,
        "romevi:projectile",
        json!({"id": 3, "weapon": 7, "x": 0.0, "y": 0.0, "z": 1.0,
            "vx": 40.0, "vy": 0.0, "vz": 0.0}),
        2,
    );
    tell(
        &mut host,
        "romevi:fire",
        json!({"x": 0.0, "y": 9.0, "z": 0.0, "owner": null, "player": 2,
            "vehicle": null, "weapon": 0}),
        3,
    );
    turn(&mut host);
    tick(&mut host, 5);
    assert_eq!(
        seen(&mut host),
        [
            vec![
                json!("boom"),
                json!(4),
                json!(16.5),
                json!(1.0),
                json!(2),
                json!(0),
                json!(true),
                Value::Null,
                json!(3)
            ],
            vec![
                json!("boom"),
                json!(7),
                json!(1.0),
                json!(0.5),
                Value::Null,
                json!(0),
                json!(false),
                Value::Null,
                Value::Null
            ],
            vec![
                json!("launched"),
                json!(2),
                json!(3),
                json!(7),
                json!(1.0),
                json!(40.0)
            ],
            vec![
                json!("burning"),
                json!(9.0),
                Value::Null,
                json!(2),
                json!(0),
                json!(3)
            ],
        ]
    );
}

#[test]
fn a_player_s_health_is_the_server_s_word() {
    let fixture = Fixture::new(
        r#"
        Command.Register('heal', function(_, args)
            local player = Player.Get(tonumber(args[1]))
            seen('heal', player:SetHealth(120))
        end)
        Command.Register('fire', function(_, args)
            seen('fire', Player.Get(tonumber(args[1])):SetOnFire(Player.Get(1)))
        end)
        "#,
    );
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
    let id = member.id.get();
    assert_eq!(id, 1, "the first to join");
    let mut host = fixture.host(Some(std::sync::Arc::downgrade(&server.shared)));
    // Player 2 is known to the resources but not to the server's world.
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    // Not spawned yet: refused.
    run(&mut host, &format!("heal {id}"));
    assert_eq!(
        seen(&mut host),
        [vec![json!("heal"), json!(false), json!("not-spawned")]]
    );
    // Spawned: the server's world takes it. One the world does not know is gone.
    super::spawned(&host.book, 1);
    super::spawned(&host.book, 2);
    run(&mut host, "heal 1");
    run(&mut host, "heal 2");
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("heal"), json!(true), Value::Null],
            vec![json!("heal"), json!(false), json!("gone")],
        ]
    );
    // Set alight once spawned, blamed on a player.
    let blasts = run(&mut host, "fire 1");
    assert_eq!(seen(&mut host), [vec![json!("fire"), json!(true)]]);
    assert!(blasts.iter().any(|action| matches!(
        action,
        WorldAction::Blast(
            _,
            romevi_script::Blast::Ignite {
                owner: Some(1),
                player: Some(1),
                ..
            }
        )
    )));
}

#[test]
fn a_damage_handler_refuses_a_hit_by_returning_false_or_cancelling() {
    let fixture = Fixture::new(
        r#"
        Player.OnDamaged(function(player, hit)
            if hit.cause == 'fire' then Event.Cancel() end
        end)
        Player.OnDamaged(function(player, hit)
            return hit.weapon ~= 7
        end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    let asked = |host: &mut Host, hit: Value| {
        crate::resources::api::player::damage_asked(&mut host.runtime, 2, hit)
    };
    let shot = |weapon: u32| json!({"attacker": 1, "weapon": weapon, "damage": 10.0, "health": 190.0, "bone": 0});
    assert!(asked(&mut host, shot(3)), "allowed");
    assert!(!asked(&mut host, shot(7)), "refused by returning false");
    assert!(
        !asked(
            &mut host,
            json!({"attacker": null, "weapon": 0, "damage": 10.0, "health": 190.0, "bone": 0,
                "cause": "fire"})
        ),
        "refused by Event.Cancel"
    );
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}

const RIFLE: &str = "WEAPONSPEC_AUTORIFLE_ASSAULT_DEFAULT";
const PISTOL: &str = "WEAPONSPEC_PISTOL_SERVICE_DEFAULT";

/// Which weapons count as given (`weapons_from_game`): a second weapon leaves the first in the
/// wheel, still given, and each is given until it is taken by name or as the one in hand.
#[test]
fn a_weapon_is_given_until_it_is_taken_the_one_in_the_wheel_too() {
    let fixture = Fixture::new(
        "Command.Register('give', function(_, args)
            assert(Player.Get(1):GiveWeapon(args[1]))
        end)
        Command.Register('take', function(_, args)
            assert(Player.Get(1):RemoveWeapon(args[1]))
        end)",
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1)]);
    turn(&mut host);
    let mut rules = Rules::default();
    // Whether the rifle and the pistol are given, after `line`.
    let mut given = |line: &str| {
        for action in run(&mut host, line) {
            if let WorldAction::Fight(resource, rule) = action {
                rules.change(&resource, rule);
            }
        }
        assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
        [RIFLE, PISTOL].map(|weapon| rules.gave(PlayerId::new(1), joaat(weapon)))
    };
    assert_eq!(given(&format!("give {RIFLE}")), [true, false]);
    // The first stays in the wheel.
    assert_eq!(given(&format!("give {PISTOL}")), [true, true]);
    // By name, not the one in hand: the one in hand stays given.
    assert_eq!(given(&format!("take {RIFLE}")), [false, true]);
    assert_eq!(given("take"), [false, false]);
    assert_eq!(given(&format!("give {RIFLE}")), [true, false]);
}
