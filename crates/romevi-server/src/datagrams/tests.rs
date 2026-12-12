use super::*;
use romevi_session::{
    Connection, Motion, Transform,
    datagram::{ENTITIES, MOTION, Reassembly},
    shared_world::entities::{Kind, Pose, Spawn, State, Task, Update},
};
fn pair(server: &Server) -> (Connection, Connection, thread::JoinHandle<()>) {
    let listener = server.listener.try_clone().unwrap();
    let shared = Arc::clone(&server.shared);
    let accept = thread::spawn(move || {
        let workers = (0..2)
            .map(|_| {
                let (socket, _) = listener.accept().unwrap();
                let shared = Arc::clone(&shared);
                thread::spawn(move || {
                    assert!(shared.serve(socket).is_err());
                })
            })
            .collect::<Vec<_>>();
        for worker in workers {
            worker.join().unwrap();
        }
    });
    let address = server.local_addr().unwrap();
    let mut first = Connection::join(address, "first", "").unwrap();
    let mut second = Connection::join(address, "second", "").unwrap();
    for (client, x) in [(&mut first, 0.0), (&mut second, 2.0)] {
        let snapshot = client.snapshot().unwrap();
        client.report_loaded(snapshot.world_epoch).unwrap();
        client
            .synchronize(
                snapshot.world_epoch,
                Motion {
                    sequence: 1,
                    transform: Some(Transform::new([x, 0.0, 0.0], 0.0).unwrap()),
                },
            )
            .unwrap();
    }
    // SYNC goes over UDP without an answer: wait until the server has both poses, or a slow
    // machine sends the test's own datagrams before them.
    let deadline = Instant::now() + Duration::from_secs(5);
    while {
        let lobby = server.shared.lobby.lock().unwrap();
        server.shared.world_players(&lobby).len() < 2
    } {
        assert!(Instant::now() < deadline, "the poses never arrived");
        thread::sleep(Duration::from_millis(5));
    }
    (first, second, accept)
}
fn server() -> Server {
    Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 2,
        key: String::new(),
    })
    .unwrap()
}
fn packet(client: &Connection, lane: u8, sequence: u64, payload: &str) -> Vec<u8> {
    datagram::encode(
        &Packet {
            lane,
            response: false,
            player: client.player_id.get(),
            sequence,
            part: 0,
            count: 1,
            payload: payload.as_bytes(),
        },
        &datagram::key(client.channel_identity().2),
    )
    .unwrap()
}
#[test]
fn client_negotiates_udp_and_its_movement_reaches_the_other_player() {
    let server = server();
    server
        .set_datagrams("127.0.0.1:0".parse().unwrap())
        .unwrap();
    let (mut first, mut second, accept) = pair(&server);
    first.enable_datagrams().unwrap();
    assert!(first.uses_datagrams());
    first
        .synchronize(
            0,
            Motion {
                sequence: 2,
                transform: Some(Transform::new([0.25, 0.0, 0.0], 0.0).unwrap()),
            },
        )
        .unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        let snapshot = second.snapshot().unwrap();
        if snapshot
            .players
            .iter()
            .find(|player| player.id == first.player_id)
            .and_then(|player| player.motion?.transform)
            .is_some_and(|pose| (pose.position()[0] - 0.25).abs() < 0.001)
        {
            break;
        }
        assert!(
            Instant::now() < until,
            "UDP movement never reached authoritative state"
        );
    }
    drop(first);
    drop(second);
    accept.join().unwrap();
}
#[test]
fn udp_rejects_replay_foreign_addresses_critical_commands_and_revoked_launchers() {
    let server = server();
    server
        .set_datagrams("127.0.0.1:0".parse().unwrap())
        .unwrap();
    let (first, second, accept) = pair(&server);
    let shared = &server.shared;
    let source = "127.0.0.1:45000".parse().unwrap();
    let now = Instant::now();
    let poll = packet(&first, MOTION, 1, "POLL");
    assert!(
        !shared
            .datagram_answer(source, &poll, now)
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        shared.datagram_answer(source, &poll, now + Duration::from_millis(100)),
        Err(Error::Rate)
    ));
    assert!(
        shared
            .datagram_answer(
                "192.0.2.1:45000".parse().unwrap(),
                &packet(&first, MOTION, 2, "POLL"),
                now + Duration::from_millis(100)
            )
            .is_err()
    );
    assert!(
        shared
            .datagram_answer(
                source,
                &packet(&first, MOTION, 2, "EVENT money anything"),
                now + Duration::from_millis(100)
            )
            .is_err()
    );
    let mut forged = packet(&first, MOTION, 2, "POLL");
    forged[26] ^= 1;
    assert!(
        shared
            .datagram_answer(source, &forged, now + Duration::from_millis(100))
            .is_err()
    );
    server.require_launcher();
    assert!(matches!(
        shared.datagram_answer(
            source,
            &packet(&first, MOTION, 3, "POLL"),
            now + Duration::from_millis(200)
        ),
        Err(Error::Launcher)
    ));
    drop(first);
    drop(second);
    accept.join().unwrap();
}
#[test]
fn large_world_state_crosses_real_udp_as_bounded_authenticated_fragments() {
    let server = server();
    let udp = server
        .set_datagrams("127.0.0.1:0".parse().unwrap())
        .unwrap();
    server
        .set_world(std::path::Path::new(":memory:"), None)
        .unwrap();
    let mut random = [0; 8];
    getrandom::fill(&mut random).unwrap();
    let path = std::env::temp_dir().join(format!(
        "romevi-udp-population-{}.json",
        u64::from_le_bytes(random)
    ));
    let spawns = (0u16..24)
        .map(|index| Spawn {
            key: format!("test-car-{index}"),
            kind: Kind::Vehicle,
            model: 0x1234,
            driver_model: None,
            pose: Pose {
                position: [f32::from(index), 0.0, 0.0],
                heading: 0.0,
                velocity: [0.0; 3],
            },
            task: Task::Parked,
        })
        .collect::<Vec<_>>();
    std::fs::write(&path, serde_json::to_vec(&spawns).unwrap()).unwrap();
    server.set_population(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let (first, second, accept) = pair(&server);
    let snapshot = romevi_session::parse_snapshot(&server.shared.state(None).unwrap()).unwrap();
    let world = snapshot
        .events
        .iter()
        .find(|event| event.name == "romevi:world")
        .unwrap()
        .args[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let update = Update {
        world: world.clone(),
        capabilities: romevi_session::shared_world::entities::VEHICLES,
        reports: Vec::new(),
    };
    let payload = format!(
        "WORLD {}",
        romevi_session::resource::encode(&serde_json::to_vec(&update).unwrap())
    );
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.connect(udp).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    socket.send(&packet(&first, ENTITIES, 1, &payload)).unwrap();
    let mut assembly = Reassembly::default();
    let secret = datagram::key(first.channel_identity().2);
    let mut bytes = [0; datagram::MTU + 1];
    let mut received = 0;
    let frame = loop {
        let size = socket.recv(&mut bytes).unwrap();
        assert!(size <= datagram::MTU);
        received += 1;
        let packet = datagram::decode(&bytes[..size], &secret).unwrap();
        if let Some((lane, text)) = assembly.push(&packet, Instant::now()).unwrap() {
            assert_eq!(lane, ENTITIES);
            break text;
        }
        assert!(received <= usize::from(datagram::MAX_PARTS));
    };
    assert!(received > 1);
    let state: State = serde_json::from_slice(
        &romevi_session::resource::decode(frame.strip_prefix("WORLD ").unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(state.world, world);
    assert_eq!(state.entities.len(), 24);
    drop(first);
    drop(second);
    accept.join().unwrap();
}
