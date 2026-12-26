// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The lobby's expiry (O-S7): the seats are walked only once one can be due, and a seat is
//! still freed exactly when it is due. The clock is the tests' own: `Hub::expire_lobby_at`
//! is given each moment.
use super::*;
use crate::app::hub::LEASES_EVERY;
use crate::identity::launcher::leases::leases_checked;

/// A small open server whose one player reached free roam and left, and their seat.
fn roaming() -> (Server, PlayerId) {
    let server = small();
    let id = connected(&server).id;
    (server, id)
}

/// Moments between `from` and `until` (not `until` itself), each a tenth of the way on.
fn moments_before(from: Instant, until: Instant) -> impl Iterator<Item = Instant> {
    /// The steps the way is cut in.
    const STEPS: u32 = 10;
    let step = (until - from) / STEPS;
    (0..STEPS).map(move |n| from + step * n)
}

/// One nanosecond: the moment just before another.
const NANOSECOND: Duration = Duration::from_nanos(1);

#[test]
fn a_left_seat_is_freed_exactly_when_its_grace_is_over_and_not_walked_for_before() {
    let (server, id) = roaming();
    let shared = &server.shared;
    let mut lobby = shared.lobby.lock().unwrap();
    let left = lobby.seats[&id].left.expect("left");
    let due = left + GRACE;
    // A walk after the departure (as the first ever) plans the next for when the grace is over.
    lobby.next_expiry = None;
    shared.expire_lobby_at(&mut lobby, left);
    assert_eq!(lobby.next_expiry, Some(due));
    let walks = lobby.expiry_walks;
    for moment in moments_before(left, due).chain([due - NANOSECOND]) {
        shared.expire_lobby_at(&mut lobby, moment);
        assert!(lobby.seats.contains_key(&id), "kept at {:?}", moment - left);
    }
    assert_eq!(lobby.expiry_walks, walks, "no walk before anything is due");
    shared.expire_lobby_at(&mut lobby, due);
    assert!(!lobby.seats.contains_key(&id), "freed when due");
    assert_eq!(lobby.expiry_walks, walks + 1);
}

/// `server`'s player in free roam, still connected.
fn connected(server: &Server) -> Member<'_> {
    let (member, _) = server
        .shared
        .join(&format!("JOIN {VERSION} guest player -"))
        .expect("joined");
    server
        .shared
        .request(&member, &format!("LOADED 0 {FREE_ROAM}"))
        .expect("in free roam");
    member
}

#[test]
fn a_seat_left_after_a_walk_is_still_freed_exactly_when_due() {
    let server = small();
    let shared = &server.shared;
    let member = connected(&server);
    let id = member.id;
    // The last walk (at the join) planned the next while nobody had left.
    let planned = shared.lobby.lock().unwrap().next_expiry.expect("walked");
    drop(member);
    let mut lobby = shared.lobby.lock().unwrap();
    let left = lobby.seats[&id].left.expect("left");
    let due = left + GRACE;
    assert!(
        planned <= due,
        "a departure after a walk ends no sooner than it planned"
    );
    shared.expire_lobby_at(&mut lobby, due - NANOSECOND);
    assert!(lobby.seats.contains_key(&id), "kept until due");
    assert_eq!(lobby.next_expiry, Some(due), "the walk found the departure");
    shared.expire_lobby_at(&mut lobby, due);
    assert!(!lobby.seats.contains_key(&id), "freed when due");
}

/// An open server with the fewest slots.
fn small() -> Server {
    Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 2,
        key: String::new(),
    })
    .unwrap()
}

#[test]
fn a_game_not_in_free_roam_is_let_go_exactly_when_its_wait_is_over() {
    let server = small();
    let shared = &server.shared;
    let (member, _) = shared
        .join(&format!("JOIN {VERSION} guest story -"))
        .expect("joined");
    let mut lobby = shared.lobby.lock().unwrap();
    let waiting = lobby.seats[&member.id].waiting;
    let due = waiting + FREE_ROAM_WITHIN;
    let walks = lobby.expiry_walks;
    // Each walk plans the next at most a grace on, until the wait is over.
    let mut moment = waiting;
    loop {
        shared.expire_lobby_at(&mut lobby, moment);
        assert!(lobby.seats.contains_key(&member.id));
        let next = lobby.next_expiry.expect("walked");
        if next >= due {
            break;
        }
        moment = next;
    }
    assert_eq!(lobby.next_expiry, Some(due));
    let walked = lobby.expiry_walks - walks;
    let most = FREE_ROAM_WITHIN.as_secs().div_ceil(GRACE.as_secs()) as usize;
    assert!(walked <= most, "{walked} walks in a wait of {most} graces");
    shared.expire_lobby_at(&mut lobby, due - NANOSECOND);
    assert!(lobby.seats.contains_key(&member.id), "kept until due");
    shared.expire_lobby_at(&mut lobby, due);
    assert!(!lobby.seats.contains_key(&member.id), "let go when due");
    drop(lobby);
    assert!(matches!(
        shared.removals.take(member.connection),
        Some(Error::Story)
    ));
}

/// A server that requires the launcher, and `players` connected players in free roam.
fn leased(players: usize) -> (Server, Vec<Requester>) {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: players,
        key: String::new(),
    })
    .unwrap();
    server.require_launcher();
    let shared = &server.shared;
    let members = (0..players)
        .map(|n| {
            let lease = shared.launchers.issue(None).unwrap();
            let hello = format!("JOIN {VERSION} guest p{n} - {lease}");
            let (member, _) = shared.join(&hello).expect("joined");
            let loaded = format!("LOADED 0 {FREE_ROAM}");
            shared.request(&member, &loaded).expect("in free roam");
            let asking = Requester {
                id: member.id,
                connection: member.connection,
            };
            // Its seat stays: no stream ends here.
            std::mem::forget(member);
            asking
        })
        .collect();
    (server, members)
}

/// A sync's bytes: no pose, in full.
fn bare_sync(sequence: u32) -> Vec<u8> {
    romevi_session::state::Sync {
        epoch: 0,
        sequence,
        ack: 0,
        base: 0,
        sample: None,
        reports: Vec::new(),
    }
    .encode(None)
}

#[test]
fn a_sync_looks_at_one_lease_however_many_players_there_are() {
    let leases_a_sync = |players: usize| {
        let (server, members) = leased(players);
        let shared = &server.shared;
        // The next look at everyone's is not due while this counts.
        let later = Instant::now() + Duration::from_secs(3600);
        shared.world(|lobby| lobby.next_lease_walk = Some(later));
        let before = leases_checked();
        for member in &members {
            shared.sync(member, &bare_sync(1)).expect("answered");
        }
        (leases_checked() - before) / members.len()
    };
    assert_eq!(leases_a_sync(4), 1);
    assert_eq!(leases_a_sync(64), 1);
}

#[test]
fn a_seat_whose_launcher_closed_is_freed_by_the_others_syncs_within_the_pace() {
    let (server, members) = leased(3);
    let shared = &server.shared;
    let start = Instant::now();
    let mut lobby = shared.lobby.lock().unwrap();
    lobby.next_lease_walk = None;
    shared.expire_for_sync(&mut lobby, start);
    let gone = members[1].id;
    let lease = lobby.seats[&gone].link.launcher.clone().unwrap();
    shared.launchers.0.lock().unwrap().remove(&lease);
    shared.expire_for_sync(&mut lobby, start + LEASES_EVERY - NANOSECOND);
    assert!(lobby.seats.contains_key(&gone), "not looked for yet");
    shared.expire_for_sync(&mut lobby, start + LEASES_EVERY);
    assert!(!lobby.seats.contains_key(&gone), "freed when due");
    assert_eq!(lobby.seats.len(), 2);
    // A join or a request looks at once, as ever.
    let gone = members[2].id;
    let lease = lobby.seats[&gone].link.launcher.clone().unwrap();
    shared.launchers.0.lock().unwrap().remove(&lease);
    shared.expire_lobby_at(&mut lobby, start + LEASES_EVERY + NANOSECOND);
    assert!(!lobby.seats.contains_key(&gone));
}

#[test]
fn the_number_of_players_told_follows_joins_drops_and_ends_without_counting_seats() {
    let server = small();
    let shared = &server.shared;
    let told = || shared.public_info().unwrap().players;
    assert_eq!(told(), 0);
    let member = connected(&server);
    let id = member.id;
    assert_eq!(told(), 1);
    // In its grace the seat is kept, but nobody plays on it.
    drop(member);
    assert_eq!(told(), 0);
    shared.world(|lobby| lobby.remove(id));
    assert_eq!(told(), 0);
}
