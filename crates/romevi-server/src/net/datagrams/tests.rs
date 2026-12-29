// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::{Server, ServerOptions};
use romevi_link::Connection;
use romevi_session::datagram::SPACING;
use romevi_session::{
    Transform,
    datagram::{MOTION, Packet},
    state::Sync,
};
use std::{thread, time::Duration};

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

/// The seat a game holds, as the lanes name it.
fn member(server: &Server, game: &Connection) -> Requester {
    let lobby = server.shared.lobby.lock().unwrap();
    Requester {
        id: game.player_id,
        connection: lobby.seats[&game.player_id].connection,
    }
}

/// A pose at `x` on the first axis, heading 0.
fn pose(x: f32) -> Transform {
    Transform::new([x, 0.0, 0.0], 0.0).unwrap()
}

/// Two games joined, in free roam, at x 0 and x 2, each with its first view.
fn pair(server: &Server) -> (Connection, Connection) {
    let address = server.local_addr().unwrap();
    let mut games = Vec::new();
    for (name, x) in [("first", 0.0), ("second", 2.0)] {
        let mut game = Connection::join(address, name, "").unwrap();
        game.report_loaded(0).unwrap();
        game.synchronize_waiting(0, 1, Some(pose(x)), &[], WAIT)
            .unwrap();
        games.push(game);
    }
    let second = games.pop().unwrap();
    (games.pop().unwrap(), second)
}

/// A sync datagram on the motion lane, in one part.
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

#[test]
fn players_move_over_datagrams() {
    let server = server();
    let (mut first, mut second) = pair(&server);
    let moved = first
        .synchronize_waiting(0, 2, Some(pose(0.25)), &[], WAIT)
        .unwrap();
    let until = Instant::now() + WAIT;
    let mut sequence = 2;
    loop {
        let view = second
            .synchronize_waiting(0, sequence, Some(pose(2.0)), &[], WAIT)
            .unwrap();
        let seen = view
            .players
            .iter()
            .find(|(id, _)| *id == first.player_id)
            .and_then(|(_, pose)| *pose);
        if seen.is_some_and(|pose| pose.position()[0] == 0.25) {
            break;
        }
        assert!(Instant::now() < until, "the second game never saw the move");
        sequence += 1;
        thread::sleep(SPACING);
    }
    assert!(
        moved
            .players
            .iter()
            .any(|(id, pose)| *id == second.player_id && pose.is_some()),
        "the first game sees the second"
    );
}

#[test]
fn only_one_newer_sync_at_a_time_and_only_syncs_are_taken() {
    let server = server();
    let (first, _second) = pair(&server);
    let member = member(&server, &first);
    let shared = &server.shared;
    // Past the syncs the lanes took for the game itself.
    let start = Instant::now() + Duration::from_secs(1);
    let answer = |bytes: &[u8], at: Duration| shared.datagram_answer(&member, bytes, start + at);
    let parts = answer(&packet(1000, &sync(1000)), Duration::ZERO).unwrap();
    assert!(!parts.is_empty());
    let later = Duration::from_millis(100);
    for again in [packet(1000, &sync(1000)), packet(999, &sync(999))] {
        assert!(matches!(answer(&again, later), Err(Error::Rate)));
    }
    // A few bunched together are taken, a flood is not.
    let taken = (0..20)
        .filter(|n| answer(&packet(1001 + n, &sync(1001 + n)), Duration::from_millis(1)).is_ok())
        .count();
    assert_eq!(taken, 6);
    // Not a sync at all.
    assert!(answer(&packet(1102, b"EVENT money anything"), later * 2).is_err());
    // A sync's header changed: an answer, a part of something, another lane.
    let changed = |byte: usize, value: u8| {
        let mut bytes = packet(1103, &sync(1103));
        bytes[byte] = value;
        bytes
    };
    for (n, bytes) in [changed(1, 1), changed(7, 2), changed(0, 1)]
        .into_iter()
        .enumerate()
    {
        let at = later * (3 + u32::try_from(n).unwrap());
        assert!(answer(&bytes, at).is_err(), "header change {n}");
    }
    // No payload.
    let empty = packet(1104, &sync(1104))[..datagram::HEADER].to_vec();
    assert!(answer(&empty, later * 7).is_err());
    // A launcher is required now, and the seat holds no lease.
    server.require_launcher();
    assert!(matches!(
        answer(&packet(2000, &sync(2000)), later * 8),
        Err(Error::Launcher)
    ));
}

/// A sync's bytes: the player at `x`, in full.
fn sync_at(sequence: u32, x: f32) -> Vec<u8> {
    Sync {
        epoch: 0,
        sequence,
        ack: 0,
        base: 0,
        sample: Some(romevi_session::state::Packed::pack(pose(x))),
        reports: Vec::new(),
    }
    .encode(None)
}

#[test]
fn a_sync_takes_the_worlds_lock_once() {
    use crate::app::hub::world_locks;
    let server = server();
    let (first, _second) = pair(&server);
    let member = member(&server, &first);
    let shared = &server.shared;
    let start = Instant::now() + Duration::from_secs(1);
    let answer = |bytes: &[u8], at: Duration| shared.datagram_answer(&member, bytes, start + at);
    // The datagram's number, the launcher lease, the lobby's expiry and the sync: one lock.
    let before = world_locks();
    answer(&packet(1000, &sync(1000)), Duration::ZERO).unwrap();
    assert_eq!(world_locks() - before, 1, "a sync without a pose");
    let before = world_locks();
    answer(&packet(1001, &sync_at(1001, 0.5)), SPACING).unwrap();
    assert_eq!(world_locks() - before, 1, "a sync with a pose");
    // A sync refused for its number costs the same one lock.
    let before = world_locks();
    assert!(matches!(
        answer(&packet(1001, &sync(1001)), SPACING * 2),
        Err(Error::Rate)
    ));
    assert_eq!(world_locks() - before, 1, "a refused sync");
}

#[test]
fn a_view_comes_in_numbered_parts() {
    let server = server();
    let (first, _second) = pair(&server);
    let member = member(&server, &first);
    let parts = server
        .shared
        .datagram_answer(
            &member,
            &packet(1000, &sync(1000)),
            Instant::now() + Duration::from_secs(1),
        )
        .unwrap();
    assert!((1..=usize::from(datagram::MAX_PARTS)).contains(&parts.len()));
    for (index, part) in parts.iter().enumerate() {
        assert!(part.len() <= datagram::MAX_DATAGRAM);
        let read = datagram::decode(part).unwrap();
        assert!(read.response);
        assert_eq!(read.lane, MOTION);
        assert_eq!(read.sequence, 1000);
        assert_eq!(usize::from(read.part), index);
        assert_eq!(usize::from(read.count), parts.len());
    }
}

#[test]
fn a_fast_game_is_answered_as_often_as_it_syncs_only_while_something_moves_near() {
    let server = server();
    let (first, second) = pair(&server);
    let (one, two) = (member(&server, &first), member(&server, &second));
    let shared = &server.shared;
    let start = Instant::now() + Duration::from_secs(1);
    let every = Duration::from_millis(u64::from(shared.sync_spacing()));
    assert_eq!(every, SPACING / 2);
    let answered = |from: u32, moving: bool| {
        (0..40u32)
            .filter(|n| {
                let (number, at) = (from + n, start + every * (from + n - 1000));
                let mut there = pose(2.0);
                if moving {
                    let velocity = [2.0, 0.0, 0.0];
                    let action = romevi_session::Action {
                        velocity,
                        ..there.action()
                    };
                    there = there.with_action(action).unwrap();
                }
                let theirs = Sync {
                    sample: Some(romevi_session::state::Packed::pack(there)),
                    ..Sync::decode(&sync(number), |_| None).unwrap()
                };
                let theirs = packet(number, &theirs.encode(None));
                shared.datagram_answer(&two, &theirs, at).unwrap();
                let mine = packet(number, &sync_at(number, 0.0));
                !shared.datagram_answer(&one, &mine, at).unwrap().is_empty()
            })
            .count()
    };
    let still = answered(1000, false);
    assert!((20..=24).contains(&still), "{still}");
    assert_eq!(answered(1040, true), 40);
}

/// The view in `outcome`; none when a newer sync had it.
fn view(outcome: Result<Outcome, Error>) -> Option<Vec<u8>> {
    match outcome.expect("taken") {
        Outcome::Answered(answered) => Some(answered.view),
        Outcome::Superseded | Outcome::Waits(_) => None,
    }
}

#[test]
fn a_turn_takes_the_lock_once_and_answers_only_the_newest_of_a_players_syncs() {
    use crate::app::hub::world_locks;
    let server = server();
    let (first, second) = pair(&server);
    let (one, two) = (member(&server, &first), member(&server, &second));
    let shared = &server.shared;
    let start = Instant::now() + Duration::from_secs(1);
    // The lane was behind: three of the first player's wait, and one of the second's between.
    let syncs = [
        (one, 1000, sync_at(1000, 0.5)),
        (one, 1001, sync_at(1001, 1.0)),
        (two, 1000, sync_at(1000, 2.0)),
        (one, 1002, sync_at(1002, 1.5)),
    ];
    let waiting: Vec<Waiting> = syncs
        .iter()
        .zip(0..)
        .map(|((member, sequence, bytes), n)| Waiting {
            member: *member,
            bytes,
            arrival: Some(Arrival {
                sequence: *sequence,
                at: start + SPACING * n,
            }),
        })
        .collect();
    let (locks, syncs_before) = (world_locks(), shared.load.read()[0]);
    let left_out = || shared.load.superseded.load(Ordering::Relaxed);
    let left_out_before = left_out();
    let views: Vec<_> = shared
        .answer_syncs(&waiting)
        .into_iter()
        .map(view)
        .collect();
    assert_eq!(world_locks() - locks, 1, "one hold for all");
    assert_eq!(shared.load.read()[0] - syncs_before, 4);
    let answered: Vec<bool> = views.iter().map(Option::is_some).collect();
    assert_eq!(answered, [false, false, true, true]);
    assert_eq!(left_out() - left_out_before, 2);
    // All three were taken: the newest pose is kept, and the second player's view, read after
    // all were taken, has it.
    let pose = shared.world(|world| world.pose(one.id)).unwrap();
    assert_eq!(pose.position()[0], 1.5);
    let mut known = romevi_session::Deltas::default();
    let seen = known.view(views[2].as_ref().unwrap()).unwrap();
    let (_, shown) = seen.players.iter().find(|(id, _)| *id == one.id).unwrap();
    assert_eq!(shown.unwrap().position()[0], 1.5);
    // An older one that comes later is still refused, and the next still fits what was
    // confirmed.
    let late = packet(1001, &sync_at(1001, 9.0));
    assert!(matches!(
        shared.datagram_answer(&one, &late, start + SPACING * 9),
        Err(Error::Rate)
    ));
    let next = packet(1003, &sync_at(1003, 2.0));
    assert!(
        shared
            .datagram_answer(&one, &next, start + SPACING * 10)
            .is_ok()
    );
}

#[test]
fn a_refused_sync_in_a_turn_takes_none_of_the_others_along() {
    let server = server();
    let (first, second) = pair(&server);
    let (one, two) = (member(&server, &first), member(&server, &second));
    let shared = &server.shared;
    let at = Instant::now() + Duration::from_secs(1);
    let gone = Requester {
        connection: one.connection + 1000,
        ..one
    };
    let bytes = sync(1000);
    let waiting = [gone, one, two].map(|member| Waiting {
        member,
        bytes: &bytes,
        arrival: Some(Arrival { sequence: 1000, at }),
    });
    let mut outcomes = shared.answer_syncs(&waiting).into_iter();
    assert!(matches!(outcomes.next(), Some(Err(Error::Key))));
    assert!(outcomes.all(|outcome| view(outcome).is_some()));
}
