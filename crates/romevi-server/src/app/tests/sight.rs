// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who each player's game is shown, as the resources' sight hooks read it: two games over
//! loopback come into each other's view, then leave it when one moves to another bucket. A push
//! stream that closes and opens, or a connection that is taken up again, changes nobody's view.
use std::time::Duration;

use romevi_link::Connection;
use romevi_session::Transform;

use crate::world::sight::Watch;
use crate::world::sight::watch::Change;
use crate::{Server, ServerOptions};

/// Past `visibility_near`, well within the view's radius.
const APART: f32 = 20.0;
const WAIT: Duration = Duration::from_secs(5);
/// A routing bucket of its own.
const ELSEWHERE: u32 = 7;

fn pose(x: f32) -> Transform {
    Transform::new([x, 0.0, 0.0], 0.0).unwrap()
}

/// Each game synced once at its place, `sequence` its sync's number.
fn sync(games: [&mut Connection; 2], sequence: u32) {
    for (game, x) in games.into_iter().zip([0.0, APART]) {
        game.synchronize_waiting(0, sequence, Some(pose(x)), &[], WAIT)
            .unwrap();
    }
}

/// A server and two games in the world, each shown the other.
fn in_view() -> (Server, Connection, Connection) {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    let address = server.local_addr().unwrap();
    let mut one = Connection::join(address, "one", "").unwrap();
    let mut two = Connection::join(address, "two", "").unwrap();
    one.report_loaded(0).unwrap();
    two.report_loaded(0).unwrap();
    for sequence in 1..=2 {
        sync([&mut one, &mut two], sequence);
    }
    (server, one, two)
}

#[test]
fn a_push_stream_that_closes_and_opens_again_loses_nobody() {
    let (server, mut one, mut two) = in_view();
    let first = one.player_id;
    let stream = one.listen().unwrap();
    sync([&mut one, &mut two], 3);
    let mut watch = Watch::default();
    assert_eq!(watch.look(&server.shared.sights()).len(), 2);
    drop(stream);
    let stream = one.listen().unwrap();
    // What the stream's game was told begins anew; who the player is shown does not.
    assert!(server.shared.shown_players(first).is_empty());
    assert!(watch.look(&server.shared.sights()).is_empty());
    sync([&mut one, &mut two], 4);
    assert!(watch.look(&server.shared.sights()).is_empty());
    drop(stream);
    // The same for the seat taken back on a new connection, before its first view and after it.
    one.resume().unwrap();
    assert!(watch.look(&server.shared.sights()).is_empty());
    one.report_loaded(0).unwrap();
    sync([&mut one, &mut two], 5);
    assert!(watch.look(&server.shared.sights()).is_empty());
}

#[test]
fn two_games_come_into_each_other_s_view_and_leave_it_once_each_way() {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    let address = server.local_addr().unwrap();
    let mut one = Connection::join(address, "one", "").unwrap();
    let mut two = Connection::join(address, "two", "").unwrap();
    let (first, second) = (one.player_id, two.player_id);
    let mut watch = Watch::default();
    let sights = || server.shared.sights();
    // Seated, not yet in the world: nobody is shown anybody.
    assert!(watch.look(&sights()).is_empty());
    one.report_loaded(0).unwrap();
    two.report_loaded(0).unwrap();
    for sequence in 1..=2 {
        sync([&mut one, &mut two], sequence);
    }
    let gained = |viewer, target| Change {
        viewer,
        target,
        gained: true,
    };
    assert_eq!(
        watch.look(&sights()),
        [gained(first, second), gained(second, first)]
    );
    assert!(watch.look(&sights()).is_empty());
    assert!(server.shared.set_player_bucket(second, ELSEWHERE));
    sync([&mut one, &mut two], 3);
    let lost = |viewer, target| Change {
        viewer,
        target,
        gained: false,
    };
    assert_eq!(
        watch.look(&sights()),
        [lost(first, second), lost(second, first)]
    );
}
