// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Speech while many threads serve the players: a speaker's frames stay in order, what a player
//! said about being recorded counts at once, and a frame does not look at everyone.
use super::quic::{WAIT, enter, serve};
use super::*;
use crate::app::hub::world_locks;
use romevi_link::Connection;
use romevi_session::datagram::{self, voice};

/// The seat a game holds.
fn member(server: &Server, game: &Connection) -> Requester {
    let id = game.player_id;
    let connection = server.shared.world(|world| world.seats[&id].connection);
    Requester { id, connection }
}

/// `count` games within hearing of each other.
fn crowd(server: &Server, count: usize) -> Vec<Connection> {
    server.set_voice(50.0).unwrap();
    (0..count)
        .map(|n| enter(server, &format!("p{n}"), n as f32))
        .collect()
}

#[test]
fn every_listener_hears_each_speakers_frames_in_order_on_many_lanes() {
    const PLAYERS: usize = 6;
    /// Within the rate a speaker is held to, however fast this PC is.
    const FRAMES: u32 = 28;
    let server = serve(PLAYERS);
    server.set_threads(&[("sv_threads".to_owned(), "8".to_owned())]);
    let games = crowd(&server, PLAYERS);
    let lanes: Vec<_> = games.iter().map(Connection::voice_lane).collect();
    thread::scope(|scope| {
        for lane in &lanes {
            scope.spawn(move || {
                for sequence in 1..=FRAMES {
                    lane.send(&voice::speak(sequence, b"opus").unwrap())
                        .unwrap();
                }
            });
        }
        for lane in &lanes {
            scope.spawn(move || {
                let until = Instant::now() + WAIT;
                let mut heard: BTreeMap<u64, u32> = BTreeMap::new();
                while heard.len() < PLAYERS - 1 || heard.values().any(|last| *last < FRAMES) {
                    for bytes in lane.wait(until).unwrap() {
                        let frame = voice::relayed(&bytes).unwrap();
                        let last = heard.entry(frame.speaker).or_default();
                        assert_eq!(frame.sequence, *last + 1, "in order, none missing");
                        *last = frame.sequence;
                    }
                    assert!(Instant::now() < until, "{heard:?}");
                }
            });
        }
    });
}

#[test]
fn a_frame_of_speech_neither_takes_the_worlds_lock_nor_looks_at_everyone() {
    let server = serve(4);
    let games = crowd(&server, 3);
    let (speaker, now) = (member(&server, &games[0]), Instant::now());
    let speak = |sequence: u32| {
        let bytes = voice::speak(sequence, b"opus").unwrap();
        let packet = datagram::decode(&bytes).unwrap();
        server
            .shared
            .voice_datagram(&speaker, &packet, now)
            .unwrap()
    };
    assert_eq!(speak(1).len(), 2);
    let before = world_locks();
    for sequence in 2..=20 {
        assert_eq!(speak(sequence).len(), 2);
    }
    assert_eq!(world_locks() - before, 0);
    // Someone in another bucket does not hear the next frame, and one who left neither.
    assert!(server.shared.set_player_bucket(games[1].player_id, 7));
    assert_eq!(speak(21).len(), 1);
    server
        .shared
        .world(|world| world.remove(games[2].player_id));
    assert!(speak(22).is_empty());
}

#[test]
fn no_frame_is_marked_once_the_server_has_the_players_no() {
    let server = serve(4);
    let games = crowd(&server, 2);
    let speaker = member(&server, &games[0]);
    let (id, start) = (speaker.id.get(), Instant::now());
    let say = |on| {
        let set = |talk: &mut crate::world::voice::Talk| {
            talk.recordable(id, speaker.connection, on);
        };
        server.shared.voice_talk(set).unwrap();
    };
    let marked = |sequence: u32| {
        // At a speaker's own pace, so that none is refused for the rate.
        let now = start + Duration::from_millis(40) * sequence;
        let bytes = voice::speak(sequence, b"opus").unwrap();
        let packet = datagram::decode(&bytes).unwrap();
        let sent = server
            .shared
            .voice_datagram(&speaker, &packet, now)
            .unwrap();
        voice::relayed(&sent[0].1).unwrap().recordable
    };
    let mut sequence = 0;
    for _ in 0..200 {
        say(true);
        sequence += 1;
        assert!(marked(sequence), "a yes counts with the next frame");
        // The no comes on another thread, while the player speaks on.
        let taken = AtomicBool::new(false);
        thread::scope(|scope| {
            scope.spawn(|| {
                say(false);
                taken.store(true, Ordering::Release);
            });
            loop {
                let no = taken.load(Ordering::Acquire);
                sequence += 1;
                let marked = marked(sequence);
                assert!(!(no && marked), "marked after the no");
                if no {
                    break;
                }
            }
        });
    }
    // And a yes on another connection than the one that speaks never counts.
    let elsewhere = |talk: &mut crate::world::voice::Talk| {
        talk.recordable(id, speaker.connection + 1, true);
    };
    server.shared.voice_talk(elsewhere).unwrap();
    assert!(!marked(sequence + 1));
}

#[test]
fn a_playback_turn_with_nothing_due_looks_at_nobody() {
    let server = serve(4);
    let _games = crowd(&server, 2);
    let before = world_locks();
    server.shared.play_turn(Instant::now());
    assert_eq!(world_locks(), before);
}
