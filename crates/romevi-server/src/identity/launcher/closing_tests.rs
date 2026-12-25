// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a launcher says as it closes its lease, and whose seat that frees.
use super::leases::LIFE;
use super::tests::{LeaseClient, players_server};
use crate::world::departures::{Departure, Way};
use crate::world::roster::GRACE;
use romevi_session::{PlayerId, VERSION};
use serde_json::{Value, json};
use std::time::Instant;

/// An account server that asks for a launcher, and one that does not (a development server).
fn servers() -> [(crate::Server, Vec<(u64, String)>); 2] {
    let names = ["ada", "bob"];
    let (strict, players) = players_server(&names);
    let (open, others) = players_server(&names);
    open.develop().unwrap();
    [(strict, players), (open, others)]
}

/// `ada`'s seat, taken with `lease` where the server asks for one.
fn seated(server: &crate::Server, name: &str, ticket: &str, lease: Option<&str>) -> PlayerId {
    let lease = lease.unwrap_or_default();
    let (member, _) = server
        .shared
        .join(&format!("JOIN {VERSION} guest {name} - {ticket} {lease}"))
        .expect(name);
    let id = member.id;
    // The connection stays with the seat: dropping the member would end it.
    std::mem::forget(member);
    id
}

fn close(why: &str) -> Value {
    json!({ "op": "close", "why": why })
}

#[test]
fn each_way_of_leaving_frees_the_seat_at_once_on_every_server() {
    let cases = [
        (close("quit"), Departure::Left(Way::Quit)),
        (close("switch"), Departure::Left(Way::OtherServer)),
        (close("single-player"), Departure::Left(Way::SinglePlayer)),
        (
            json!({ "op": "close", "why": "crash", "code": 1 }),
            Departure::Crashed(Some(1)),
        ),
    ];
    for (request, departure) in cases {
        for (server, players) in servers() {
            let shared = &server.shared;
            let (profile, ticket) = &players[0];
            let lease = shared.launchers.issue(Some(*profile)).unwrap();
            let used = shared.requires_launcher().then_some(lease.as_str());
            let ada = seated(&server, "ada", ticket, used);
            shared.launcher_closed(&lease, Some(*profile), &request);
            shared.world(|world| {
                assert!(!world.seats.contains_key(&ada), "{request}");
                assert_eq!(world.take_departure(ada), Some(departure));
                assert_eq!(world.take_departure(ada), None, "told once");
            });
        }
    }
}

#[test]
fn a_launcher_frees_only_its_own_players_seat() {
    for (server, players) in servers() {
        let shared = &server.shared;
        let leases: Vec<String> = players
            .iter()
            .map(|(profile, _)| shared.launchers.issue(Some(*profile)).unwrap())
            .collect();
        let used = |n: usize| shared.requires_launcher().then_some(leases[n].as_str());
        let ada = seated(&server, "ada", &players[0].1, used(0));
        let bob = seated(&server, "bob", &players[1].1, used(1));
        shared.launcher_closed(&leases[0], Some(players[0].0), &close("quit"));
        shared.world(|world| {
            assert!(!world.seats.contains_key(&ada));
            assert!(world.seats.contains_key(&bob));
        });
        // A lease nobody plays with, of nobody or of a profile that has no seat, frees nothing.
        shared.launcher_closed("l1.other", None, &close("quit"));
        shared.launcher_closed("l1.other", Some(players[0].0), &close("quit"));
        assert!(shared.world(|world| world.seats.contains_key(&bob)));
    }
}

#[test]
fn a_lease_closed_without_a_reason_frees_the_seat_only_where_one_is_needed() {
    for (server, players) in servers() {
        let shared = &server.shared;
        let (profile, ticket) = &players[0];
        let lease = shared.launchers.issue(Some(*profile)).unwrap();
        let required = shared.requires_launcher();
        let ada = seated(&server, "ada", ticket, required.then_some(lease.as_str()));
        shared.launcher_closed(&lease, Some(*profile), &json!({ "op": "close" }));
        shared.world(|world| {
            assert_eq!(world.seats.contains_key(&ada), !required);
            let departure = required.then_some(Departure::Unsaid);
            assert_eq!(world.take_departure(ada), departure);
        });
    }
}

#[test]
fn a_seat_in_its_grace_is_freed_by_a_late_word() {
    let [_, (server, players)] = servers();
    let shared = &server.shared;
    let (profile, ticket) = &players[0];
    let (member, _) = shared
        .join(&format!("JOIN {VERSION} guest ada - {ticket}"))
        .unwrap();
    let ada = member.id;
    // The connection is lost first.
    drop(member);
    assert!(shared.world(|world| world.seats[&ada].left.is_some()));
    shared.launcher_closed("l1.any", Some(*profile), &close("crash"));
    shared.world(|world| {
        assert!(!world.seats.contains_key(&ada));
        assert_eq!(world.take_departure(ada), Some(Departure::Crashed(None)));
    });
}

#[test]
fn a_seat_that_was_only_lost_has_no_departure() {
    let [_, (server, players)] = servers();
    let shared = &server.shared;
    let (member, _) = shared
        .join(&format!("JOIN {VERSION} guest ada - {}", players[0].1))
        .unwrap();
    let ada = member.id;
    drop(member);
    let mut lobby = shared.lock_world();
    shared.expire_lobby_at(&mut lobby, Instant::now() + GRACE);
    assert!(!lobby.seats.contains_key(&ada));
    assert_eq!(lobby.take_departure(ada), None);
}

#[test]
fn the_lease_of_a_start_never_frees_a_seat_of_the_same_profile() {
    let [_, (server, players)] = servers();
    let key = server.shared.accounts.get().unwrap().public_key();
    server.serve_in_background();
    let address = server.local_addr().unwrap();
    let (_, ticket) = &players[0];
    let ada = seated(&server, "ada", ticket, None);
    let here = || server.shared.world(|world| world.seats.contains_key(&ada));

    let mut start = LeaseClient::connect(address, &key, 1);
    let open = json!({ "op": "open", "role": "guest", "ticket": ticket });
    assert_eq!(start.call(open)["ttl_ms"], LIFE.as_millis() as u64);
    assert_eq!(start.call(json!({ "op": "start" }))["starting"], true);
    assert_eq!(start.call(close("quit"))["closed"], true);
    assert!(here(), "nobody is seated for a start");

    // The lease of the game itself does, over the same stream.
    let mut game = LeaseClient::connect(address, &key, 2);
    game.call(json!({ "op": "open", "role": "guest", "ticket": ticket }));
    assert_eq!(game.call(close("quit"))["closed"], true);
    assert!(!here());
}
