// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game that says goodbye as it leaves, end to end over QUIC.
use super::quic::{WAIT, enter, serve};
use super::*;
use crate::world::departures::{Departure, Way};
use romevi_link::Goodbye;

#[test]
fn a_goodbye_frees_the_seat_and_a_connection_dropped_without_one_keeps_it() {
    let server = serve(8);
    let words = [
        (Goodbye::Left, Departure::Left(Way::Out)),
        (Goodbye::OtherServer, Departure::Left(Way::OtherServer)),
        (Goodbye::LauncherGone, Departure::Left(Way::Launcher)),
        (Goodbye::Failed, Departure::Failed),
    ];
    let quiet = enter(&server, "quiet", 0.0);
    let kept = quiet.player_id;
    for (goodbye, departure) in words {
        let game = enter(&server, "leaver", 1.0);
        let id = game.player_id;
        game.say_goodbye(goodbye);
        drop(game);
        let until = Instant::now() + WAIT;
        while server.shared.world(|world| world.seats.contains_key(&id)) {
            assert!(Instant::now() < until, "the seat was not freed");
            thread::sleep(Duration::from_millis(5));
        }
        let told = server.shared.world(|world| world.take_departure(id));
        assert_eq!(told, Some(departure));
    }
    // A game that makes another connection says nothing.
    drop(quiet);
    let until = Instant::now() + WAIT;
    while server
        .shared
        .world(|world| world.seats[&kept].left.is_none())
    {
        assert!(Instant::now() < until, "the seat was not let go");
        thread::sleep(Duration::from_millis(5));
    }
}
