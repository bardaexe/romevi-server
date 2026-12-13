use super::*;
use romevi_session::{Connection, Transform, datagram::MOTION, state::Sync};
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
                1,
                Some(Transform::new([x, 0.0, 0.0], 0.0).unwrap()),
            )
            .unwrap();
    }
    // SYNC goes over UDP without an answer: wait until the server has both poses, or a slow
    // machine sends the test's own datagrams before them.
    let deadline = Instant::now() + Duration::from_secs(5);
    while {
        let lobby = server.shared.lobby.lock().unwrap();
        lobby
            .players
            .values()
            .filter(|player| player.motion.is_some())
            .count()
            < 2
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
/// A sync's bytes: no pose, in full.
fn sync(sequence: u32) -> Vec<u8> {
    Sync {
        epoch: 0,
        sequence,
        ack: 0,
        base: 0,
        sample: None,
        reports: Vec::new(),
    }
    .encode(None)
}
fn packet(client: &Connection, lane: u8, sequence: u64, payload: &[u8]) -> Vec<u8> {
    datagram::encode(
        &Packet {
            lane,
            response: false,
            player: client.player_id.get(),
            sequence,
            part: 0,
            count: 1,
            payload,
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
        .synchronize(0, 2, Some(Transform::new([0.25, 0.0, 0.0], 0.0).unwrap()))
        .unwrap();
    // The other player, over TCP, is sent the new position in its view.
    let until = Instant::now() + Duration::from_secs(3);
    let mut sequence = 1;
    loop {
        sequence += 1;
        let updates = second
            .synchronize(
                0,
                sequence,
                Some(Transform::new([2.0, 0.0, 0.0], 0.0).unwrap()),
            )
            .unwrap();
        if updates.iter().any(|update| {
            update.players.iter().any(|(id, pose)| {
                *id == first.player_id
                    && pose.is_some_and(|pose| (pose.position()[0] - 0.25).abs() < 0.001)
            })
        }) {
            break;
        }
        assert!(
            Instant::now() < until,
            "UDP movement never reached the other player"
        );
        thread::sleep(Duration::from_millis(30));
    }
    // And the view answering its datagrams reaches the first player.
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        sequence += 1;
        let updates = first
            .synchronize(
                0,
                sequence,
                Some(Transform::new([0.25, 0.0, 0.0], 0.0).unwrap()),
            )
            .unwrap();
        if updates
            .iter()
            .any(|update| update.players.iter().any(|(id, _)| *id == second.player_id))
        {
            break;
        }
        assert!(Instant::now() < until, "no view came back over UDP");
        thread::sleep(Duration::from_millis(60));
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
    let poll = packet(&first, MOTION, 1, &sync(1));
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
                &packet(&first, MOTION, 2, &sync(2)),
                now + Duration::from_millis(100)
            )
            .is_err()
    );
    assert!(
        shared
            .datagram_answer(
                source,
                &packet(&first, MOTION, 2, b"EVENT money anything"),
                now + Duration::from_millis(100)
            )
            .is_err()
    );
    let mut forged = packet(&first, MOTION, 2, &sync(2));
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
            &packet(&first, MOTION, 3, &sync(3)),
            now + Duration::from_millis(200)
        ),
        Err(Error::Launcher)
    ));
    drop(first);
    drop(second);
    accept.join().unwrap();
}
