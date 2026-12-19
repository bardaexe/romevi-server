// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How many a server seats: one at the fewest, [`romevi_session::PLAYER_CEILING`] at the most.

use super::*;
use romevi_session::parse_snapshot;

/// An open server on this PC (no accounts, no key) with `capacity` slots, if it may have them.
fn bind(capacity: usize) -> std::io::Result<Server> {
    Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity,
        key: String::new(),
    })
}

/// `JOIN` as a guest called `name`, keeping only the seat.
fn join<'a>(shared: &'a Hub, name: &str) -> Result<Member<'a>, Error> {
    shared
        .join(&format!("JOIN {VERSION} guest {name} -"))
        .map(|(member, _)| member)
}

#[test]
fn a_server_seats_one_to_the_ceiling() {
    for capacity in [0, romevi_session::PLAYER_CEILING + 1] {
        assert!(bind(capacity).is_err(), "{capacity}");
    }
    // A server for one player.
    let single = bind(1).expect("a server for one");
    let _alone = join(&single.shared, "a").expect("a");
    assert!(matches!(join(&single.shared, "b"), Err(Error::Full)));
    // A full server at the ceiling: its roster is longer than a frame, and still read whole.
    let full = bind(romevi_session::PLAYER_CEILING).expect("a full server");
    let members: Vec<Member<'_>> = (1..=romevi_session::PLAYER_CEILING)
        .map(|n| join(&full.shared, &format!("p{n}")).expect("a seat"))
        .collect();
    assert!(matches!(join(&full.shared, "extra"), Err(Error::Full)));
    let roster = full.shared.state(None).expect("roster");
    assert!(
        roster.len() > romevi_session::FRAME_LIMIT,
        "{}",
        roster.len()
    );
    assert!(roster.len() <= romevi_session::ROSTER_LIMIT);
    let read = parse_snapshot(&roster).expect("parsed");
    assert_eq!(read.players.len(), members.len());
}
