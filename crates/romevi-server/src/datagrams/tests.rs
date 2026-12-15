// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::{Server, ServerOptions};
use romevi_session::{Connection, Transform, datagram::MOTION, state::Sync};

fn server() -> Server {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 2,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    server
}

fn pose(x: f32) -> Option<Transform> {
    Some(Transform::new([x, 0.0, 0.0], 0.0).unwrap())
}

/// Two games in the world, at x 0 and x 2, each with its first view.
fn pair(server: &Server) -> (Connection, Connection) {
    let address = server.local_addr().unwrap();
    let mut first = Connection::join(address, "first", "").unwrap();
    let mut second = Connection::join(address, "second", "").unwrap();
    for (client, x) in [(&mut first, 0.0), (&mut second, 2.0)] {
        let snapshot = client.snapshot().unwrap();
        client.report_loaded(snapshot.world_epoch).unwrap();
        client
            .synchronize_waiting(snapshot.world_epoch, 1, pose(x), &[], WAIT)
            .unwrap();
    }
    (first, second)
}

const WAIT: Duration = Duration::from_secs(5);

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

fn packet(sequence: u32, payload: &[u8]) -> Vec<u8> {
    datagram::encode(&Packet {
        lane: MOTION,
        response: false,
        sequence,
        part: 0,
        count: 1,
        payload,
    })
    .unwrap()
}

/// The seat a game holds, as the state thread names it.
fn member(server: &Server, game: &Connection) -> Requester {
    let lobby = server.shared.lobby.lock().unwrap();
    Requester {
        id: game.player_id,
        connection: lobby.seats[&game.player_id].connection,
    }
}

#[test]
fn movement_goes_as_datagrams_and_reaches_the_other_player() {
    let server = server();
    let (mut first, mut second) = pair(&server);
    first
        .synchronize_waiting(0, 2, pose(0.25), &[], WAIT)
        .unwrap();
    // The other player is sent the new position in its view.
    let until = Instant::now() + WAIT;
    let mut sequence = 1;
    loop {
        sequence += 1;
        let update = second
            .synchronize_waiting(0, sequence, pose(2.0), &[], WAIT)
            .unwrap();
        if update.players.iter().any(|(id, pose)| {
            *id == first.player_id
                && pose.is_some_and(|pose| (pose.position()[0] - 0.25).abs() < 0.001)
        }) {
            break;
        }
        assert!(
            Instant::now() < until,
            "the movement never reached the other player"
        );
    }
    // And the first player sees the second.
    let update = first
        .synchronize_waiting(0, 3, pose(0.25), &[], WAIT)
        .unwrap();
    assert!(update.players.iter().any(|(id, _)| *id == second.player_id));
}

#[test]
fn a_seat_takes_one_newer_sync_at_a_time_and_only_motion() {
    let server = server();
    let (first, _second) = pair(&server);
    let shared = &server.shared;
    let member = member(&server, &first);
    // The state thread's own syncs went before: well past them.
    let now = Instant::now() + Duration::from_secs(1);
    let fresh = packet(1000, &sync(1000));
    assert!(
        !shared
            .datagram_answer(&member, &fresh, now)
            .unwrap()
            .is_empty()
    );
    // Again, or an older one, even later: stale.
    for stale in [&fresh, &packet(999, &sync(999))] {
        assert!(matches!(
            shared.datagram_answer(&member, stale, now + Duration::from_millis(100)),
            Err(Error::Rate)
        ));
    }
    // A newer one sooner than 50 ms after: dropped too.
    assert!(matches!(
        shared.datagram_answer(
            &member,
            &packet(1001, &sync(1001)),
            now + Duration::from_millis(20)
        ),
        Err(Error::Rate)
    ));
    // Not a sync: refused, whatever it says.
    assert!(
        shared
            .datagram_answer(
                &member,
                &packet(1002, b"EVENT money anything"),
                now + Duration::from_millis(200)
            )
            .is_err()
    );
    // An answer, a part of something, another lane, nothing: not a sync.
    let mut answer = packet(1003, &sync(1003));
    answer[1] = 1;
    let mut part = packet(1004, &sync(1004));
    part[7] = 2;
    let mut lane = packet(1005, &sync(1005));
    lane[0] = 1;
    for bad in [answer, part, lane, packet(1006, b"")] {
        assert!(
            shared
                .datagram_answer(&member, &bad, now + Duration::from_millis(300))
                .is_err()
        );
    }
    // A launcher that is no longer there: refused.
    server.require_launcher();
    assert!(matches!(
        shared.datagram_answer(
            &member,
            &packet(1010, &sync(1010)),
            now + Duration::from_millis(400)
        ),
        Err(Error::Launcher)
    ));
}

#[test]
fn a_large_view_comes_in_parts() {
    let server = server();
    let (first, _second) = pair(&server);
    let member = member(&server, &first);
    let now = Instant::now() + Duration::from_secs(1);
    let parts = server
        .shared
        .datagram_answer(&member, &packet(1000, &sync(1000)), now)
        .unwrap();
    let count = parts.len();
    assert!((1..=usize::from(datagram::MAX_PARTS)).contains(&count));
    for (index, part) in parts.iter().enumerate() {
        assert!(part.len() <= datagram::MAX_DATAGRAM);
        let packet = datagram::decode(part).unwrap();
        assert!(packet.response);
        assert_eq!(
            (
                packet.sequence,
                usize::from(packet.part),
                usize::from(packet.count)
            ),
            (1000, index, count)
        );
    }
}
