//! `Player`, `Fight`, `World`, `Streets`, `Command.OnReply` and the shared world's settings, as
//! resources use them: real resources in the resource host, which the tests drive as the server
//! does. A resource reports what it saw to player 1's game (`seen`), which never leaves.
use super::super::host::{Host, WorldAction};
use romevi_script::{FightRule, ScriptPlayer};
use romevi_session::resource::Event;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

static NEXT: AtomicU64 = AtomicU64::new(1);

struct Fixture(PathBuf);

impl Fixture {
    fn new(script: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "romevi-players-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let root = path.join("mode");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("manifest.lua"), "server_script 'server.lua'").unwrap();
        let prelude = "local function seen(...) TriggerClientEvent('seen', 1, ...) end\n";
        std::fs::write(root.join("server.lua"), format!("{prelude}{script}")).unwrap();
        Self(path)
    }

    fn host(&self, world: Option<std::sync::Weak<crate::Shared>>) -> Host {
        let host = Host::with_world(
            self.0.clone(),
            self.0.join("framework.sqlite"),
            vec!["mode".into()],
            world,
        )
        .unwrap();
        assert!(host.failed.is_empty(), "{:?}", host.failed);
        host
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn grant(host: &Host, line: &str) {
    host.runtime
        .permissions()
        .write()
        .unwrap()
        .apply(&romevi_script::ace::Change::parse(line).unwrap().unwrap())
        .unwrap();
}

fn player(id: u64) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: format!("p{id}"),
        identifier: Some(format!("romevi:{id}")),
        coords: Some([1.0, 2.0, 10.0]),
        admin: false,
        account: Some(format!("acc{id}")),
        dead: Some(false),
        health: Some(200.0),
    }
}

/// One turn of the host: what it hands the world, after the script errors were checked.
fn turn(host: &mut Host) -> Vec<WorldAction> {
    let errors: Vec<String> = host.runtime.errors.iter().cloned().collect();
    assert!(errors.is_empty(), "{errors:#?}");
    host.outgoing()
}

/// Run a console line (a command of the resource), then a turn.
fn run(host: &mut Host, line: &str) -> Vec<WorldAction> {
    host.console(line).unwrap();
    turn(host)
}

/// Let the clock reach `ms`, then a turn.
fn tick(host: &mut Host, ms: u64) -> Vec<WorldAction> {
    host.runtime
        .tick(Duration::from_millis(ms), Duration::from_millis(100));
    turn(host)
}

/// What the resource reported since the last call, each as its values.
fn seen(host: &mut Host) -> Vec<Vec<Value>> {
    let queue = host.queues.get_mut(&1).expect("player 1 is here");
    let mut found = Vec::new();
    queue.retain(|event| {
        if event.name == "seen" {
            found.push(event.args.clone());
            false
        } else {
            true
        }
    });
    found
}

/// The events of player `id`'s queue named `name`, taken out of it.
fn taken(host: &mut Host, id: u64, name: &str) -> Vec<Vec<Value>> {
    let Some(queue) = host.queues.get_mut(&id) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    queue.retain(|event| {
        if event.name == name {
            found.push(event.args.clone());
            false
        } else {
            true
        }
    });
    found
}

#[test]
fn players_are_one_object_each_found_by_id_and_account_and_heard_joining_and_leaving() {
    let fixture = Fixture::new(
        r#"
        Player.OnJoining(function(player)
            seen('joining', player.Id, player.Name, tostring(player), player == Player.Get(player.Id))
        end)
        Player.OnLeft(function(player, reason)
            Thread.Wait(10)
            seen('left', player.Id, player.Name, player.Account, reason, player:IsConnected(),
                Player.Get(player.Id) == nil, player:Kick('x'), player:SetHealth(1))
        end)
        local kept = {}
        Command.Register('check', function()
            assert(Player.Count() == 3)
            local all = Player.All()
            assert(#all == 3 and all[1].Id == 1 and all[3].Id == 3)
            local two = Player.Get(2)
            kept[two] = 'mine'
            assert(kept[Player.Get(2)] == 'mine', 'one object per player')
            assert(Player.GetByAccount('acc2') == two and Player.GetByAccount('account:acc2') == two)
            assert(Player.GetByAccount('nobody') == nil and Player.Get(99) == nil)
            assert(Player.Get(1048577) == nil, 'an entity id is not a player')
            assert(two.Name == 'p2' and two.Account == 'account:acc2' and two.Id == 2)
            local ids = two:GetIdentifiers()
            assert(ids[1] == 'account:acc2' and ids[2] == 'romevi:2')
            assert(two:IsConnected() and not two:IsAdmin() and not two:IsDead())
            assert(two:GetPosition() == Vector3(1, 2, 10) and two:GetHealth() == 200)
            assert(not two:IsSpawned())
            assert(not two:IsAllowed('command.kick'))
            assert(Player.Get(3):IsAdmin() and Player.Get(3):IsAllowed('command.kick'))
            -- Closed, read-only, and called the right way.
            local ok, why = pcall(function() return two.name end)
            assert(not ok and why:find("Did you mean 'Name'"), why)
            ok, why = pcall(function() two.Name = 'x' end)
            assert(not ok and why:find('read%-only'), why)
            ok, why = pcall(two.IsConnected)
            assert(not ok and why:find('player:IsConnected'), why)
            ok, why = pcall(Json.Encode, two)
            assert(not ok, 'a player is not JSON')
            ok, why = pcall(Player.Get, 'two')
            assert(not ok and why:find('argument 1'), why)
            ok, why = pcall(function() return two:IsAllowed('') end)
            assert(not ok, 'an empty ACE object is a mistake')
            seen('checked', tostring(two))
        end)
        "#,
    );
    let mut host = fixture.host(None);
    grant(&host, "add_principal player.3 group.admin");
    host.players(vec![
        player(1),
        player(2),
        ScriptPlayer {
            admin: true,
            ..player(3)
        },
    ]);
    turn(&mut host);
    let joined = seen(&mut host);
    assert_eq!(
        joined,
        [
            vec![
                json!("joining"),
                json!(1),
                json!("p1"),
                json!("Player 1 (p1)"),
                json!(true)
            ],
            vec![
                json!("joining"),
                json!(2),
                json!("p2"),
                json!("Player 2 (p2)"),
                json!(true)
            ],
            vec![
                json!("joining"),
                json!(3),
                json!("p3"),
                json!("Player 3 (p3)"),
                json!(true)
            ],
        ]
    );
    run(&mut host, "check");
    assert_eq!(
        seen(&mut host),
        [vec![json!("checked"), json!("Player 2 (p2)")]]
    );

    // Player 2 leaves; the handler waits, then still reads the object.
    host.players(vec![player(1), player(3)]);
    tick(&mut host, 0);
    assert!(seen(&mut host).is_empty(), "the handler waits");
    tick(&mut host, 20);
    assert_eq!(
        seen(&mut host),
        [vec![
            json!("left"),
            json!(2),
            json!("p2"),
            json!("account:acc2"),
            json!("disconnected"),
            json!(false),
            json!(true),
            json!(false),
            json!(false),
            json!("gone"),
        ]]
    );
}

#[test]
fn a_player_kicked_leaves_as_kicked_and_one_whose_game_reconnected_stays_the_same_player() {
    let fixture = Fixture::new(
        r#"
        local first
        Player.OnJoining(function(player)
            first = first or player
            seen('joining', player.Id, first == player)
        end)
        Player.OnLeft(function(player, reason) seen('left', player.Id, reason) end)
        Command.Register('boot', function(_, args)
            seen('kicked', Player.Get(tonumber(args[1])):Kick('Bye.'))
        end)
        Command.Register('as', function(_, args)
            seen('ran', Player.Get(2):RunCommand('/hello there'))
        end)
        Command.Register('hello', function(player, args) seen('hello', player.Id, args[1]) end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2), player(3)]);
    host.connection(1, 11);
    host.connection(2, 12);
    host.connection(3, 14);
    turn(&mut host);
    seen(&mut host);
    // Their game reconnects: left as 'reconnected', joining again, the same object.
    host.connection(2, 13);
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("left"), json!(2), json!("reconnected")],
            vec![json!("joining"), json!(2), json!(false)],
        ]
    );
    // A command as a player runs with them as its player.
    run(&mut host, "as");
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("ran"), json!(true)],
            vec![json!("hello"), json!(2), json!("there")],
        ]
    );
    run(&mut host, "boot 2");
    host.players(vec![player(1), player(3)]);
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("kicked"), json!(true)],
            vec![json!("left"), json!(2), json!("kicked")],
        ]
    );
    // The server's own kick, from the console, is a kick too.
    let actions = run(&mut host, "kick 3 bye");
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, WorldAction::Moderate(_))),
        "the kick is the server's to carry out"
    );
    host.players(vec![player(1)]);
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [vec![json!("left"), json!(3), json!("kicked")]]
    );
}

#[test]
fn players_are_spawned_moved_armed_and_heard_spawning() {
    let fixture = Fixture::new(
        r#"
        Player.OnSpawned(function(player)
            seen('spawned', player.Id, player:IsSpawned())
            Thread.Wait(5)
            assert(player:GiveWeapon('WEAPONSPEC_PISTOL_SERVICE_DEFAULT'))
            assert(player:SetArmour(99.6))
            seen('armed', player:GetWeapon(), player:GetArmour())
        end)
        Command.Register('spawn', function()
            local two = Player.Get(2)
            assert(two:Spawn(Vector4(1, 2, 10, 90)))
            local ok, why = two:SetPosition(Vector3(5, 5, 5))
            assert(not ok and why == 'not-spawned')
            ok, why = pcall(two.Spawn, two, Vector3(0, 0, 1e9))
            assert(not ok and why:find('on the map'), why)
            ok, why = pcall(two.SetArmour, two, 101)
            assert(not ok and why:find('0 to 100'), why)
            ok, why = pcall(two.GiveWeapon, two, 0)
            assert(not ok, 'no weapon is 0')
            seen('ordered', two:IsSpawned())
        end)
        Command.Register('move', function()
            local two = Player.Get(2)
            assert(two:SetPosition({ x = 4, y = 5, z = 6 }))
            assert(two:RemoveWeapon() and two:GetWeapon() == nil)
            assert(two:Despawn())
            seen('moved', two:IsSpawned(), two:GetArmour())
        end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2)]);
    host.in_world(2, true);
    turn(&mut host);
    run(&mut host, "spawn");
    assert_eq!(seen(&mut host), [vec![json!("ordered"), json!(false)]]);
    let spawn = taken(&mut host, 2, "romevi:spawn")
        .pop()
        .expect("the spawn is sent");
    // Degrees in the API, radians on the wire.
    assert_eq!(spawn[0]["x"].as_f64(), Some(1.0));
    let heading = spawn[0]["heading"].as_f64().unwrap();
    assert!(
        (heading - std::f64::consts::FRAC_PI_2).abs() < 1e-5,
        "{heading}"
    );
    let answer = Event::new("romevi:spawned", vec![spawn[1].clone()])
        .unwrap()
        .request()
        .unwrap();
    assert_eq!(host.frame(2, &answer).unwrap(), "OK");
    let prepared = turn(&mut host)
        .into_iter()
        .find_map(|action| match action {
            WorldAction::Enter { prepared, .. } => Some(prepared),
            _ => None,
        })
        .expect("enter the world");
    host.entered(2, &prepared);
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [vec![json!("spawned"), json!(2), json!(true)]]
    );
    tick(&mut host, 10);
    let pistol = romevi_session::natives::joaat("WEAPONSPEC_PISTOL_SERVICE_DEFAULT");
    assert_eq!(
        seen(&mut host),
        [vec![json!("armed"), json!(pistol), json!(100)]]
    );
    assert_eq!(
        taken(&mut host, 2, "romevi:giveWeapon"),
        [vec![json!(pistol)]]
    );
    assert_eq!(taken(&mut host, 2, "romevi:armour"), [vec![json!(100)]]);

    // A new spawn gives their game the weapon and armour again.
    host.entered(2, &prepared);
    turn(&mut host);
    assert_eq!(taken(&mut host, 2, "romevi:giveWeapon").len(), 1);
    assert_eq!(taken(&mut host, 2, "romevi:armour").len(), 1);
    seen(&mut host);

    let actions = run(&mut host, "move");
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, WorldAction::Teleport(2, [4.0, 5.0, 6.0])))
    );
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, WorldAction::Despawn(2)))
    );
    assert_eq!(
        seen(&mut host),
        [vec![json!("moved"), json!(false), json!(100)]]
    );
}

#[test]
fn players_are_hurt_killed_and_lose_their_armour_with_their_life() {
    let fixture = Fixture::new(
        r#"
        Player.OnDamaged(function(player, hit)
            seen('hurt', player.Id, hit.attacker and hit.attacker.Id, hit.weapon, hit.damage,
                hit.health, hit.bone, hit.part, hit.cause)
        end)
        Player.OnDied(function(player, death)
            Thread.Wait(1)
            seen('died', player.Id, death.killer and death.killer.Id, death.weapon, death.bone,
                death.part, player:GetArmour())
        end)
        Command.Register('armour', function() assert(Player.Get(2):SetArmour(50)) end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2), player(3)]);
    turn(&mut host);
    run(&mut host, "armour");
    host.lifecycle(
        &Event::new(
            "romevi:playerDamaged",
            vec![
                json!({"attacker": 3, "weapon": 7, "damage": 50.0, "health": 150.0,
                "bone": 31086, "part": "head"}),
            ],
        )
        .unwrap(),
        2,
    );
    host.lifecycle(
        &Event::new(
            "romevi:playerDamaged",
            vec![
                json!({"attacker": null, "weapon": 0, "damage": 10.0, "health": 140.0,
                "bone": 0, "part": null, "cause": "fire"}),
            ],
        )
        .unwrap(),
        2,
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
            ],
            vec![
                json!("died"),
                json!(2),
                json!(3),
                json!(7),
                json!(31086),
                json!("head"),
                json!(0),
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
            assert(Fight.AddSafeZone('spawn', Vector3(1, 2, 3), 25))
            assert(Fight.RemoveSafeZone('spawn') and not Fight.RemoveSafeZone('spawn'))
            local two = Player.Get(2)
            assert(two:SetTeam('blue') and two:GetTeam() == 'blue')
            assert(Player.Get(3):GetTeam() == nil)
            for _, call in ipairs({
                function() Fight.SetWeaponDamage(1, 5000) end,
                function() Fight.AddSafeZone('bad', Vector3(0, 0, 0), -1) end,
                function() Fight.AddSafeZone('', Vector3(0, 0, 0), 1) end,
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
                weapon: romevi_session::natives::joaat("WEAPONSPEC_TEST"),
                damage: Some(40.0)
            },
            FightRule::WeaponDamage {
                weapon: 0x6370_1876,
                damage: None
            },
            FightRule::FriendlyFire { enabled: false },
            FightRule::SafeZone {
                name: "spawn".into(),
                center: [1.0, 2.0, 3.0],
                radius: Some(25.0)
            },
            // Removing a zone this resource did not add (or no longer has) is still sent.
            FightRule::SafeZone {
                name: "spawn".into(),
                center: [0.0; 3],
                radius: None
            },
            FightRule::SafeZone {
                name: "spawn".into(),
                center: [0.0; 3],
                radius: None
            },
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
                weapon: Some(romevi_session::natives::joaat("WEAPONSPEC_TEST")),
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
fn resources_refuse_street_proposals_by_answering_false_and_keep_models_out() {
    let fixture = Fixture::new(
        r#"
        Streets.OnProposed(function(player, proposal)
            seen('proposed', player.Id, proposal.model, proposal.kind, proposal.position.x)
            return proposal.kind ~= 'ped'
        end)
        Streets.OnProposed(function()
            Thread.Wait(5)
            return false
        end)
        Command.Register('models', function()
            assert(Streets.SetModelAllowed('airbus', false))
            assert(Streets.SetModelAllowed(Hash.Model('airbus'), true))
            assert(not pcall(Streets.SetModelAllowed, '', false))
            assert(not pcall(Streets.SetModelAllowed, 'airbus'))
            seen('models')
        end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    run(&mut host, "models");
    assert_eq!(seen(&mut host), [vec![json!("models")]]);
    assert!(host.street_heard());
    let proposal = |kind: &str| {
        Event::new(
            "romevi:streetEntity",
            vec![json!({"model": 77, "kind": kind, "position": [3.0, 4.0, 5.0]})],
        )
        .unwrap()
    };
    // A handler that waits before it answers has allowed; one false is enough.
    assert!(!host.street(&proposal("vehicle"), 2), "allowed");
    assert!(host.street(&proposal("ped"), 2), "refused");
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [
            vec![
                json!("proposed"),
                json!(2),
                json!(77),
                json!("vehicle"),
                json!(3.0)
            ],
            vec![
                json!("proposed"),
                json!(2),
                json!(77),
                json!("ped"),
                json!(3.0)
            ],
        ]
    );
}

#[test]
fn a_command_s_reply_to_a_player_reaches_command_on_reply_with_the_player() {
    let fixture = Fixture::new(
        r#"
        Command.OnReply(function(player, text)
            Thread.Wait(1)
            seen('reply', player.Id, text)
        end)
        Command.Register('who', function(player, args, raw)
            seen('who', player and player.Id, raw, args[1] and args[1].Id)
        end, { params = { { name = 'target', type = 'player' } } })
        Command.Register('secret', function() end, { restricted = true })
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    let typed = |host: &mut Host, line: &str| {
        host.frame(
            2,
            &Event::new(romevi_script::COMMAND_EVENT, vec![json!(line)])
                .unwrap()
                .request()
                .unwrap(),
        )
        .unwrap();
        turn(host);
    };
    typed(&mut host, "/who 1");
    typed(&mut host, "/secret");
    tick(&mut host, 5);
    let replies = seen(&mut host);
    assert_eq!(
        replies[0],
        [json!("who"), json!(2), json!("/who 1"), json!(1)]
    );
    assert_eq!(replies[1][0..2], [json!("reply"), json!(2)]);
    assert!(replies[1][2].as_str().is_some_and(|text| !text.is_empty()));
}

#[test]
fn the_shared_world_s_settings_read_as_the_server_uses_them() {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 6,
        key: String::new(),
    })
    .unwrap();
    server
        .shared
        .convars
        .write()
        .unwrap()
        .insert("population_crowd".into(), "0.5".into());
    let fixture = Fixture::new(
        r#"
        Command.Register('settings', function()
            seen(Server.GetSetting('sv_maxclients', 0), Server.GetSetting('population_crowd', 1.0),
                Server.GetSetting('hit_rewind_ms', 0), Server.GetSetting('telemetry', false),
                Server.GetSetting('street_cell_peds'), Server.GetSetting('unset_thing', 'none'))
        end)
        "#,
    );
    let mut host = fixture.host(Some(std::sync::Arc::downgrade(&server.shared)));
    host.players(vec![player(1)]);
    turn(&mut host);
    run(&mut host, "settings");
    let rewind = crate::fights::DEFAULT_REWIND_MS;
    assert_eq!(
        seen(&mut host),
        [vec![
            json!(6),
            json!(0.5),
            json!(rewind),
            json!(crate::world::Settings::from_convars(&Default::default()).telemetry),
            json!(crate::streets::DEFAULT_CELL_PEDS.to_string()),
            json!("none"),
        ]]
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
