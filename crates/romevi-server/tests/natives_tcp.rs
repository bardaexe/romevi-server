//! A headless client against a real server on a loopback socket: a server script runs game
//! natives in one player's game and gets back what they returned.

use romevi_server::{Server, ServerOptions};
use romevi_session::{
    Connection,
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
        let root = std::env::temp_dir().join(format!("romevi-natives-tcp-{}", std::process::id()));
        let game = root.join("game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("manifest.lua"), "server_script 'server.lua'").unwrap();
        std::fs::write(
            game.join("server.lua"),
            r#"
            -- Turn the player to face where their x coordinate says: three natives, two of
            -- them answered by the player's game.
            RegisterCommand('face', function(_, args)
                local player = tonumber(args[1])
                CreateThread(function()
                    local ped = AwaitNative(player, 'PLAYER_PED_ID')
                    local coords = AwaitNative(player, 'GetEntityCoords', ped, true)
                    InvokeNative(player, 'SET_ENTITY_HEADING', ped, coords.x)
                    local ok, why = pcall(AwaitNative, player, 'GET_ENTITY_HEADING', ped)
                    InvokeNative(player, 'SET_ENTITY_HEADING', ped, ok and 1 or (why:find('no such native') and 2 or 3))
                end)
            end, true)
            RegisterCommand('burst', function(_, args)
                for i = 1, 300 do
                    InvokeNative(tonumber(args[1]), 'SET_ENTITY_HEADING', nil, i)
                end
            end, true)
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

/// Poll until the server says packets wait, then take them all.
fn packets(connection: &mut Connection) -> Vec<ToClient> {
    let until = Instant::now() + Duration::from_secs(5);
    while connection.snapshot().unwrap().packets == 0 {
        assert!(Instant::now() < until, "no packet arrived");
    }
    let mut taken = Vec::new();
    while let Some(packet) = connection.pull().unwrap() {
        taken.push(packet);
    }
    taken
}

fn native(packet: &ToClient) -> (u64, &str, &[serde_json::Value]) {
    match packet {
        ToClient::Native { id, name, args } => (*id, name, args),
        other => panic!("{other:?}"),
    }
}

const PED: &str = "000000000000000A000000000000000B";

#[test]
fn a_server_script_runs_natives_in_one_players_game_and_reads_their_results() {
    let mut fixture = Fixture::start();
    let mut a = Connection::join(fixture.address, "alice", "").unwrap();
    let mut b = Connection::join(fixture.address, "bob", "").unwrap();
    let table = romevi_session::natives::table();
    let hash = |name: &str| format!("0x{:016X}", table.find(name).unwrap().hash);

    writeln!(fixture.console, "face {}", a.player_id.get()).unwrap();
    // PLAYER_PED_ID, wanting an answer; only alice's game is asked.
    let asked = packets(&mut a);
    assert_eq!(asked.len(), 1);
    let (id, name, args) = native(&asked[0]);
    assert!(id != 0 && name == hash("PLAYER_PED_ID") && args.is_empty());
    assert_eq!(b.snapshot().unwrap().packets, 0);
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
    let asked = packets(&mut a);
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
    let asked = packets(&mut a);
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
    let asked = packets(&mut a);
    assert_eq!(native(&asked[0]).2, [json!(PED), json!(2.0)]);

    // Many natives at once reach the game in order, in few round trips.
    writeln!(fixture.console, "burst {}", b.player_id.get()).unwrap();
    let mut headings = Vec::new();
    let until = Instant::now() + Duration::from_secs(5);
    while headings.len() < 300 {
        assert!(Instant::now() < until, "only {} arrived", headings.len());
        for packet in packets(&mut b) {
            let (id, _, args) = native(&packet);
            assert_eq!(id, 0);
            headings.push(args[1].as_f64().unwrap());
        }
    }
    assert_eq!(headings, (1..=300).map(f64::from).collect::<Vec<_>>());
    assert_eq!(a.snapshot().unwrap().packets, 0);
}
