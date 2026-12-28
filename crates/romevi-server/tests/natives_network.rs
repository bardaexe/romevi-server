// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A headless client against a real server on a loopback socket: a server script runs game
//! natives in one player's game and gets back what they returned.

use romevi_link::{Connection, Listener};
use romevi_server::{Server, ServerOptions};
use romevi_session::{
    Pushed,
    packet::{ToClient, ToServer},
};
use serde_json::json;
use std::{
    io::{BufReader, Write},
    net::SocketAddr,
    path::PathBuf,
    time::{Duration, Instant},
};

struct Fixture {
    root: PathBuf,
    address: SocketAddr,
    console: std::io::PipeWriter,
}

impl Fixture {
    fn start() -> Self {
        // One folder per fixture: the tests of this file run at the same time.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "romevi-natives-network-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let game = root.join("game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("manifest.toml"), "scripts = ['server.lua']").unwrap();
        std::fs::write(
            game.join("server.lua"),
            r#"
            -- Turn the player to face where their x coordinate says: three natives, two of
            -- them answered by the player's game.
            Command.Register('face', function(_, args)
                local player = Player.Get(tonumber(args[1]))
                local ped = player.Native.Await.Player.PLAYER_PED_ID()
                local coords = player.Native.Await.Entity.GET_ENTITY_COORDS(ped, true)
                player.Native.Entity.SET_ENTITY_HEADING(ped, coords.x)
                local ok, why = pcall(player.Native.Await.Entity.GET_ENTITY_HEADING, ped)
                player.Native.Entity.SET_ENTITY_HEADING(ped, ok and 1 or (why:find('no such native') and 2 or 3))
            end, { restricted = true })
            -- The scripting API: natives hang off the player.
            Command.Register('modern', function(_, args)
                local player = Player.Get(tonumber(args[1]))
                player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)
                local health = player.Native.Await.Entity.GET_ENTITY_HEALTH(player)
                local ped = player.Native.Await.Player.PLAYER_PED_ID()
                player.Native.Entity.SET_ENTITY_HEALTH(ped, health + 1, nil, false, false)
                local ok, why = pcall(player.Native.Await.Entity.GET_ENTITY_HEALTH, ped)
                player.Native.Entity.SET_ENTITY_HEALTH(player, why:find('gone') and 7 or 8, nil, false, false)
            end, { restricted = true })
            -- A struct the game fills, given back in a struct it reads, and a weapon's GUID.
            Command.Register('buffers', function(_, args)
                local player = Player.Get(tonumber(args[1]))
                local point = Native.Struct(0x1C)
                if player.Native.Await.Misc._GET_RANDOM_POINT_NEAR_COORDS(Vector3(1, 2, 3), point) then
                    local nav = Native.Struct(0x78):Set(0x08, 'vector3', point:Get(0x08, 'vector3'))
                    player.Native.Task.TASK_FOLLOW_NAV_MESH_TO_COORD(player, nav:Set(0x18, 'float', 2.0))
                end
                local weapon = player.Native.Await.Weapon._GET_PED_EQUIPPED_WEAPON_GUID(player, Native.Out('guid'))
                player.Native.Weapon.SET_AMMO_IN_CLIP(player, weapon, 12)
            end, { restricted = true })
            -- Where a bone is in a game: the rotation comes back as a heading that is set.
            Command.Register('bone', function(_, args)
                local player = Player.Get(tonumber(args[1]))
                local bone = player:AskBone('hand'):Await()
                player.Native.Entity.SET_ENTITY_HEADING(player, math.round(bone.rotation.z))
            end, { restricted = true })
            Command.Register('burst', function(_, args)
                local player = Player.Get(tonumber(args[1]))
                for i = 1, 300 do
                    player.Native.Entity.SET_ENTITY_HEADING(player, i)
                end
            end, { restricted = true })
            "#,
        )
        .unwrap();
        let server = Server::bind(ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        server.set_world(&root.join("world.sqlite"), None).unwrap();
        server
            .set_resource_list(
                root.clone(),
                root.join("framework.sqlite"),
                vec!["game".into()],
            )
            .unwrap();
        let (input, console) = std::io::pipe().unwrap();
        server.resource_console_from(BufReader::new(input)).unwrap();
        let address = server.local_addr().unwrap();
        // The server thread ends with the test process.
        std::thread::spawn(move || server.run());
        Self {
            root,
            address,
            console,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// What the server pushes next: the first packets within 5 s, and any right behind them.
fn packets(listener: &Listener) -> Vec<ToClient> {
    let until = Instant::now() + Duration::from_secs(5);
    let mut taken = Vec::new();
    while taken.is_empty() {
        let left = until.saturating_duration_since(Instant::now());
        match listener.wait(left) {
            Some(Pushed::Packets(packets)) => taken.extend(not_orders(packets)),
            Some(Pushed::Closed(error)) => panic!("the push stream ended: {error}"),
            None => panic!("no packet arrived"),
        }
    }
    while let Some(pushed) = listener.wait(Duration::from_millis(50)) {
        match pushed {
            Pushed::Packets(packets) => taken.extend(not_orders(packets)),
            Pushed::Closed(error) => panic!("the push stream ended: {error}"),
        }
    }
    taken
}

/// Whether no packet is pushed for a moment.
fn no_packets(listener: &Listener) -> bool {
    loop {
        match listener.wait(Duration::from_millis(200)) {
            None => return true,
            // The server's orders (its world's clock among them) come on their own.
            Some(Pushed::Packets(packets))
                if packets
                    .iter()
                    .all(|packet| matches!(packet, ToClient::Order(_))) => {}
            Some(Pushed::Packets(_)) => return false,
            Some(Pushed::Closed(error)) => panic!("the push stream ended: {error}"),
        }
    }
}

fn native(packet: &ToClient) -> (u64, &str, &[serde_json::Value]) {
    match packet {
        ToClient::Native { id, name, args, .. } => (*id, name, args),
        other => panic!("{other:?}"),
    }
}

const PED: &str = "000000000000000A000000000000000B";

#[test]
fn a_server_script_runs_natives_in_one_players_game_and_reads_their_results() {
    let mut fixture = Fixture::start();
    let mut a = Connection::join(fixture.address, "alice", "").unwrap();
    let mut b = Connection::join(fixture.address, "bob", "").unwrap();
    let (heard_a, heard_b) = (a.listen().unwrap(), b.listen().unwrap());
    let table = romevi_natives::table();
    let hash = |name: &str| format!("0x{:016X}", table.find(name).unwrap().hash);

    writeln!(fixture.console, "face {}", a.player_id.get()).unwrap();
    // PLAYER_PED_ID, wanting an answer; only alice's game is asked.
    let asked = packets(&heard_a);
    assert_eq!(asked.len(), 1);
    let (id, name, args) = native(&asked[0]);
    assert!(id != 0 && name == hash("PLAYER_PED_ID") && args.is_empty());
    // The game is told which resource asked, for its errors and log.
    assert!(matches!(&asked[0], ToClient::Native { resource: Some(r), .. } if r == "game"));
    assert!(no_packets(&heard_b));
    // Bob's game cannot answer for alice's, and a made-up answer is nobody's.
    b.push(&ToServer::NativeResult {
        id,
        error: None,
        results: vec![json!("FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF")],
    })
    .unwrap();
    a.push(&ToServer::NativeResult {
        id: id + 77,
        error: None,
        results: vec![json!(null)],
    })
    .unwrap();
    a.push(&ToServer::NativeResult {
        id,
        error: None,
        results: vec![json!(PED)],
    })
    .unwrap();

    // GET_ENTITY_COORDS with the ped the first native gave.
    let asked = packets(&heard_a);
    assert_eq!(asked.len(), 1);
    let (id, name, args) = native(&asked[0]);
    assert!(id != 0 && name == hash("GET_ENTITY_COORDS"));
    assert_eq!(args, [json!(PED), json!(true)]);
    a.push(&ToServer::NativeResult {
        id,
        error: None,
        results: vec![json!({"x": 123.5, "y": -40.0, "z": 12.0})],
    })
    .unwrap();

    // SET_ENTITY_HEADING with the x it read: no answer wanted. Then one the game refuses.
    let asked = packets(&heard_a);
    assert_eq!(asked.len(), 2, "{asked:?}");
    let (id, name, args) = native(&asked[0]);
    assert!(id == 0 && name == hash("SET_ENTITY_HEADING"));
    assert_eq!(args, [json!(PED), json!(123.5)]);
    let (id, name, _) = native(&asked[1]);
    assert!(id != 0 && name == hash("GET_ENTITY_HEADING"));
    // Several answers ride in one PUSH; the script sees the game's refusal as an error.
    assert_eq!(
        a.push_all(&[
            ToServer::NativeResult {
                id: id + 500,
                error: None,
                results: vec![],
            },
            ToServer::NativeResult {
                id,
                error: Some("this game build has no such native".into()),
                results: vec![],
            },
        ])
        .unwrap(),
        2
    );
    let asked = packets(&heard_a);
    assert_eq!(native(&asked[0]).2, [json!(PED), json!(2.0)]);

    // Many natives at once reach the game in order, in few round trips.
    writeln!(fixture.console, "burst {}", b.player_id.get()).unwrap();
    let mut headings = Vec::new();
    let until = Instant::now() + Duration::from_secs(5);
    while headings.len() < 300 {
        assert!(Instant::now() < until, "only {} arrived", headings.len());
        for packet in packets(&heard_b) {
            let (id, _, args) = native(&packet);
            assert_eq!(id, 0);
            headings.push(args[1].as_f64().unwrap());
        }
    }
    assert_eq!(headings, (1..=300).map(f64::from).collect::<Vec<_>>());
    assert!(no_packets(&heard_a));
}

#[test]
fn the_scripting_api_sends_natives_from_the_player_and_awaits_their_results() {
    let mut fixture = Fixture::start();
    let mut a = Connection::join(fixture.address, "alice", "").unwrap();
    let heard_a = a.listen().unwrap();
    let table = romevi_natives::table();
    let hash = |name: &str| format!("0x{:016X}", table.find(name).unwrap().hash);
    let me = a.player_id.get();

    writeln!(fixture.console, "modern {me}").unwrap();
    // Sent and forgotten, then one awaited: the player stands for their ped in their game.
    let asked = packets(&heard_a);
    assert_eq!(asked.len(), 2, "{asked:?}");
    let (id, name, args) = native(&asked[0]);
    assert!(id == 0 && name == hash("CLEAR_PED_BLOOD_DAMAGE"));
    assert_eq!(args, [json!({ "player": me })]);
    let (id, name, args) = native(&asked[1]);
    assert!(id != 0 && name == hash("GET_ENTITY_HEALTH"));
    assert_eq!(args, [json!({ "player": me })]);
    a.push(&ToServer::NativeResult {
        id,
        error: None,
        results: vec![json!(150)],
    })
    .unwrap();
    let asked = packets(&heard_a);
    let (id, name, _) = native(&asked[0]);
    assert!(id != 0 && name == hash("PLAYER_PED_ID"));
    a.push(&ToServer::NativeResult {
        id,
        error: None,
        results: vec![json!(PED)],
    })
    .unwrap();
    // The handle goes back to the game it came from; then the game refuses one call.
    let asked = packets(&heard_a);
    assert_eq!(asked.len(), 2, "{asked:?}");
    let (id, name, args) = native(&asked[0]);
    assert!(id == 0 && name == hash("SET_ENTITY_HEALTH"));
    assert_eq!(args[..2], [json!(PED), json!(151)]);
    let (id, _, _) = native(&asked[1]);
    a.push(&ToServer::NativeResult {
        id,
        error: Some("the entity is gone".into()),
        results: vec![],
    })
    .unwrap();
    let asked = packets(&heard_a);
    assert_eq!(
        native(&asked[0]).2[..2],
        [json!({ "player": me }), json!(7)]
    );
}

#[test]
fn structs_and_guids_cross_to_the_game_and_back() {
    let mut fixture = Fixture::start();
    let mut a = Connection::join(fixture.address, "alice", "").unwrap();
    let heard_a = a.listen().unwrap();
    let me = a.player_id.get();
    let answer = |a: &mut Connection, id, results| {
        a.push(&ToServer::NativeResult {
            id,
            error: None,
            results,
        })
        .unwrap();
    };

    writeln!(fixture.console, "buffers {me}").unwrap();
    let asked = packets(&heard_a);
    let (id, _, args) = native(&asked[0]);
    assert_eq!(args[1], json!({ "struct": { "size": 0x1C } }));
    // The point (4, 5, 6) at offset 8, as the game leaves it.
    let point = "0000000000000000000080400000A0400000C0400000000000000000";
    answer(&mut a, id, vec![json!(true), json!({ "struct": point })]);
    let asked = packets(&heard_a);
    assert_eq!(asked.len(), 2, "{asked:?}");
    let (_, name, args) = native(&asked[0]);
    let mut args = args.to_vec();
    assert_eq!(
        args[1],
        json!({ "struct": { "size": 0x78, "set": [
            [0x08, "vector3", { "x": 4.0, "y": 5.0, "z": 6.0 }],
            [0x18, "float", 2.0],
        ] } })
    );
    // As the game does: resolve the player to its ped, then lay the call out.
    romevi_session::native_args::resolve_handles(&mut args, |_| None, |_| Some(7)).unwrap();
    let nav = romevi_natives::table().find(name).unwrap();
    let mut scratch = romevi_natives::Scratch::heap(romevi_natives::SCRATCH_BYTES);
    assert!(romevi_natives::marshal(nav, &args, &mut scratch).is_ok());
    let (id, _, args) = native(&asked[1]);
    assert_eq!(args[1], json!({ "out": "guid" }));
    answer(&mut a, id, vec![json!(PED)]);
    let asked = packets(&heard_a);
    let (_, _, args) = native(&asked[0]);
    assert_eq!(
        args,
        [json!({ "player": me }), json!({ "guid": PED }), json!(12)]
    );
}

#[test]
fn a_bone_s_rotation_reaches_a_script_in_degrees() {
    let mut fixture = Fixture::start();
    let mut a = Connection::join(fixture.address, "alice", "").unwrap();
    let heard_a = a.listen().unwrap();
    writeln!(fixture.console, "bone {}", a.player_id.get()).unwrap();
    // Its index, its place, and its rotation as the game gives it: radians.
    for result in [
        json!(3),
        json!({"x": 1.0, "y": 2.0, "z": 3.0}),
        json!({"x": 0.0, "y": 0.0, "z": std::f64::consts::FRAC_PI_2}),
    ] {
        let asked = packets(&heard_a);
        let (id, _, _) = native(&asked[0]);
        a.push(&ToServer::NativeResult {
            id,
            error: None,
            results: vec![result],
        })
        .unwrap();
    }
    let asked = packets(&heard_a);
    let degrees = native(&asked[0]).2[1].as_f64().unwrap();
    assert_eq!(degrees, 90.0);
}

/// The packets of `packets` that are not the server's orders, which come on their own (the
/// world's clock, the relationship groups) and are not what these tests look at.
fn not_orders(packets: Vec<ToClient>) -> Vec<ToClient> {
    packets
        .into_iter()
        .filter(|packet| !matches!(packet, ToClient::Order(_)))
        .collect()
}
