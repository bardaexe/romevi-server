// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's sit over QUIC: one game says its player sits, a game that shows them is told; the
//! server ends it when the player's state leaves the seat.

use std::time::{Duration, Instant};

use romevi_link::Connection;
use romevi_session::order::{Order, Sits};
use romevi_session::packet::{ToClient, ToServer};
use romevi_session::sit::Sit;
use romevi_session::{Action, Pushed, Transform};

use crate::{Server, ServerOptions};

/// How long a test waits for a server's answer.
const WAIT: Duration = Duration::from_secs(5);
/// How long a stream is read for an order that must not come.
const QUIET: Duration = Duration::from_millis(300);
const BENCH: [f32; 3] = [10.0, 0.0, 0.0];
/// Beyond every view radius from the bench.
const OUT_OF_VIEW: f32 = 1000.0;

fn pose(x: f32) -> Transform {
    Transform::new([x, 0.0, 0.0], 0.0)
        .unwrap()
        .with_action(Action::default())
        .unwrap()
}

fn serve() -> Server {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    server
}

/// A game in the world, its player at `x`.
fn join(server: &Server, name: &str, x: f32) -> Connection {
    let mut game = Connection::join(server.local_addr().unwrap(), name, "").unwrap();
    game.report_loaded(0).unwrap();
    for sequence in 1..=2 {
        game.synchronize_waiting(0, sequence, Some(pose(x)), &[], WAIT)
            .unwrap();
    }
    game
}

/// The next `sits` order on a push stream, if one comes within [`WAIT`].
fn next_sits(stream: &romevi_link::Listener) -> Option<Vec<(u64, Option<Sit>)>> {
    sits_within(stream, WAIT)
}

/// The next `sits` order on a push stream, if one comes within `wait`.
fn sits_within(
    stream: &romevi_link::Listener,
    wait: Duration,
) -> Option<Vec<(u64, Option<Sit>)>> {
    let until = Instant::now() + wait;
    while Instant::now() < until {
        let Some(Pushed::Packets(packets)) = stream.wait(Duration::from_millis(50)) else {
            continue;
        };
        for packet in packets {
            if let ToClient::Order(Order::Sits(Sits { players })) = packet {
                return Some(players);
            }
        }
    }
    None
}

fn bench() -> Sit {
    Sit {
        scenario: 0x0BAD_CAFE,
        at: BENCH,
        heading: 90.0,
    }
}

#[test]
fn a_sit_is_told_to_the_other_games_and_ends_when_the_player_walks_off() {
    let server = serve();
    let mut sitter = join(&server, "sitter", BENCH[0] + 0.5);
    let mut watcher = join(&server, "watcher", 0.0);
    let stream = watcher.listen().unwrap();
    let mut far = join(&server, "far", OUT_OF_VIEW);
    let far_stream = far.listen().unwrap();
    // What a game is told follows its views since its stream opened.
    for (game, x) in [(&mut watcher, 0.0), (&mut far, OUT_OF_VIEW)] {
        game.synchronize_waiting(0, 3, Some(pose(x)), &[], WAIT)
            .unwrap();
    }
    let id = sitter.player_id.get();
    sitter.push(&ToServer::Sit { sit: Some(bench()) }).unwrap();
    assert_eq!(next_sits(&stream), Some(vec![(id, Some(bench()))]));
    // A game that shows the player only now hears it with its first view.
    let mut late = join(&server, "late", 0.0);
    let late_stream = late.listen().unwrap();
    late.synchronize_waiting(0, 3, Some(pose(0.0)), &[], WAIT)
        .unwrap();
    assert_eq!(next_sits(&late_stream), Some(vec![(id, Some(bench()))]));
    // The sitter's state leaves the seat: the server ends the sit itself.
    sitter
        .synchronize_waiting(0, 3, Some(pose(BENCH[0] + 20.0)), &[], WAIT)
        .unwrap();
    assert_eq!(next_sits(&stream), Some(vec![(id, None)]));
    // The game that never showed the player was told nothing of it.
    assert_eq!(sits_within(&far_stream, QUIET), None);
}

#[test]
fn a_seat_far_from_the_player_is_not_taken() {
    let server = serve();
    let mut sitter = join(&server, "sitter", BENCH[0] + 2.5);
    // A push returns once the server has taken the packet.
    sitter.push(&ToServer::Sit { sit: Some(bench()) }).unwrap();
    let id = sitter.player_id;
    assert_eq!(server.shared.world(|world| world.sits.get(id)), None);
    // Beside the player it is taken.
    sitter
        .synchronize_waiting(0, 3, Some(pose(BENCH[0])), &[], WAIT)
        .unwrap();
    sitter.push(&ToServer::Sit { sit: Some(bench()) }).unwrap();
    assert_eq!(
        server.shared.world(|world| world.sits.get(id)),
        Some(bench())
    );
}
