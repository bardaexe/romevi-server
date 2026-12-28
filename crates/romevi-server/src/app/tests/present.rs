// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whom an update waits for: who plays, who waits to be let in and whose game is starting.
use std::time::Instant;

use romevi_session::PlayerId;

use crate::app::comings::Starting;
use crate::app::{Seat, SeatLink};
use crate::identity::arrivals::Newcomer;

use crate::{Server, ServerOptions};

#[test]
fn an_update_waits_for_players_arrivals_and_starting_games() {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let hub = &server.shared;
    assert_eq!(hub.present(), 0);

    let starting = Starting::announced("Ana", &hub.games_starting());
    assert_eq!(hub.present(), 1);
    drop(starting);
    assert_eq!(hub.present(), 0);

    let who = Newcomer {
        name: "Bo".into(),
        account: None,
        profile: None,
        lease: None,
    };
    let (arrival, _answers) = hub.arrive(who).unwrap();
    assert_eq!(hub.present(), 1);
    hub.arrival_left(arrival);
    assert_eq!(hub.present(), 0);

    hub.world(|lobby| {
        let link = SeatLink::new("token".into(), None);
        let connection = lobby.connect();
        let seat = Seat::new(link, connection, Instant::now());
        lobby.seats.insert(PlayerId::new(1), seat);
    });
    assert_eq!(hub.present(), 1);
}
