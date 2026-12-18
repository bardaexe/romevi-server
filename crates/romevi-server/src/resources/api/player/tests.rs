// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Player` as resources use it (fights and blasts in `combat_tests.rs`; `Streets`,
//! `Command.OnReply` and the world's settings in `server_tests.rs`): real resources in the resource host, which the tests drive as the server
//! does. A resource reports what it saw with `seen` (`resources::tests::SEEN`).
use crate::resources::host::{Host, WorldAction};
use romevi_script::ScriptPlayer;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

pub(super) static NEXT: AtomicU64 = AtomicU64::new(1);

pub(super) struct Fixture(pub(super) PathBuf);

impl Fixture {
    pub(super) fn new(script: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "romevi-players-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        // A folder left by an earlier process of the same id is emptied first.
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let folder = root.join("mode");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("manifest.lua"), "script 'server.lua'").unwrap();
        std::fs::write(
            folder.join("server.lua"),
            format!("{}\n{script}", crate::resources::tests::SEEN),
        )
        .unwrap();
        Self(root)
    }

    pub(super) fn host(&self, world: Option<std::sync::Weak<crate::app::Hub>>) -> Host {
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

pub(super) fn grant(host: &Host, line: &str) {
    host.runtime
        .permissions()
        .write()
        .unwrap()
        .apply(&romevi_script::ace::Change::parse(line).unwrap().unwrap())
        .unwrap();
}

pub(super) fn player(id: u64) -> ScriptPlayer {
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
pub(super) fn turn(host: &mut Host) -> Vec<WorldAction> {
    let errors: Vec<String> = host.runtime.errors.iter().cloned().collect();
    assert!(errors.is_empty(), "{errors:#?}");
    host.outgoing()
}

/// Run a console line (a command of the resource), then a turn.
pub(super) fn run(host: &mut Host, line: &str) -> Vec<WorldAction> {
    host.console(line).unwrap();
    turn(host)
}

/// Let the clock reach `ms`, then a turn.
pub(super) fn tick(host: &mut Host, ms: u64) -> Vec<WorldAction> {
    host.runtime
        .tick(Duration::from_millis(ms), Duration::from_millis(100));
    turn(host)
}

/// What the resource reported since the last call, each as its values.
pub(super) fn seen(host: &mut Host) -> Vec<Vec<Value>> {
    crate::resources::tests::seen(host)
}

/// The events of player `id`'s queue named `name`, taken out of it.
pub(super) fn taken(host: &mut Host, id: u64, name: &str) -> Vec<Vec<Value>> {
    let Some(queue) = host.queues.get_mut(&id) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    queue.retain(|order| {
        if order.name() == name {
            found.push(crate::heard::as_event(order).args);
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
fn a_player_whose_game_ended_itself_leaves_as_crashed_unless_it_came_back() {
    let fixture =
        Fixture::new("Player.OnLeft(function(player, reason) seen('left', player.Id, reason) end)");
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2)]);
    host.connection(1, 11);
    host.connection(2, 12);
    turn(&mut host);
    let ended = romevi_session::packet::ToServer::Ended {
        reason: "a native faulted".into(),
        resource: None,
        native: None,
    }
    .encode()
    .unwrap();
    // Player 1's game ends itself and comes back on a new connection: the end no longer holds.
    host.push(1, &ended).unwrap();
    host.connection(1, 13);
    // Player 2's game ends itself and their seat goes.
    host.push(2, &ended).unwrap();
    host.players(vec![player(1)]);
    turn(&mut host);
    host.players(Vec::new());
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("left"), json!(1), json!("reconnected")],
            vec![json!("left"), json!(2), json!("crashed")],
            vec![json!("left"), json!(1), json!("disconnected")],
        ]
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
    let spawn = taken(&mut host, 2, "spawn")
        .pop()
        .expect("the spawn is sent");
    // Degrees in the API, radians on the wire.
    assert_eq!(spawn[0]["x"].as_f64(), Some(1.0));
    let heading = spawn[0]["heading"].as_f64().unwrap();
    assert!(
        (heading - std::f64::consts::FRAC_PI_2).abs() < 1e-5,
        "{heading}"
    );
    let token = spawn[0]["token"].as_str().unwrap().to_owned();
    let answer =
        romevi_session::packet::ToServer::Spawned(romevi_session::order::Spawned { token });
    host.push(2, &answer.encode().unwrap()).unwrap();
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
    let pistol = romevi_natives::joaat("WEAPONSPEC_PISTOL_SERVICE_DEFAULT");
    assert_eq!(
        seen(&mut host),
        [vec![json!("armed"), json!(pistol), json!(100)]]
    );
    assert_eq!(
        taken(&mut host, 2, "giveWeapon"),
        [vec![json!({"weapon": pistol})]]
    );
    assert_eq!(
        taken(&mut host, 2, "armour"),
        [vec![json!({"amount": 100})]]
    );

    // A new spawn gives their game the weapon and armour again.
    host.entered(2, &prepared);
    turn(&mut host);
    assert_eq!(taken(&mut host, 2, "giveWeapon").len(), 1);
    assert_eq!(taken(&mut host, 2, "armour").len(), 1);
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
