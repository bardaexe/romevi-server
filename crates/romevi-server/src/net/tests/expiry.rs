// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The lobby's expiry (O-S7): the seats are walked only once one can be due, and a seat is
//! still freed exactly when it is due. The clock is the tests' own: `Hub::expire_lobby_at`
//! is given each moment.
use super::*;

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
