// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Server and game end to end over QUIC: on loopback, and on an in-memory network that loses
//! and reorders.
use super::*;
use crate::world::voice::Membership;
use romevi_link::Connection;
use romevi_quic::{Conditions, MemoryNetwork, Reason, Trust};
use romevi_session::{
    Pushed, Transform,
    datagram::voice::{self, Heard},
};

pub(super) const WAIT: Duration = Duration::from_secs(5);

pub(super) fn serve(capacity: usize) -> Server {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    server
}

/// A pose `x` along the first axis, facing the first heading.
fn pose(x: f32) -> Option<Transform> {
    Some(Transform::new([x, 0.0, 0.0], 0.0).expect("a pose"))
}

/// A game in the world, pinned to the server's key, with its first view.
pub(super) fn enter(server: &Server, name: &str, x: f32) -> Connection {
    let address = server.local_addr().unwrap();
    let trust = Trust::Key(server.server_key());
    let mut game = Connection::join_with_launcher(address, trust, name, "", None, None).unwrap();
    game.report_loaded(0).unwrap();
    game.synchronize_waiting(0, 1, pose(x), &[], WAIT).unwrap();
    game
}

/// The number of the connection that holds `game`'s seat.
fn seat_connection(server: &Server, game: &Connection) -> u64 {
    server.shared.lobby.lock().unwrap().seats[&game.player_id].connection
}

/// Why the game's connection was closed, once it is (at most `within`).
fn closed_within(game: &Connection, within: Duration) -> Error {
    let until = Instant::now() + within;
    loop {
        if let Some(error) = game.closed() {
            return error;
        }
        assert!(Instant::now() < until, "the connection was not closed");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_game_joins_asks_listens_moves_talks_and_is_looked_at_over_quic() {
    let server = serve(4);
    server.set_voice(30.0).unwrap();
    let mut first = enter(&server, "first", 0.0);
    let mut second = enter(&server, "second", 2.0);
    // Requests on the control stream.
    let roster = first.snapshot().unwrap();
    assert_eq!(roster.players.len(), 2);
    // The push stream: what the server sends on its own arrives with no request.
    let stream = first.listen().unwrap();
    server
        .shared
        .set_player_health(first.player_id, 150.0)
        .unwrap();
    let until = Instant::now() + WAIT;
    loop {
        if let Some(Pushed::Packets(packets)) = stream.wait(Duration::from_millis(100))
            && crate::heard::orders(packets)
                .iter()
                .any(|event| event.name == romevi_session::order::DAMAGE)
        {
            break;
        }
        assert!(Instant::now() < until, "nothing was pushed");
    }
    // Motion, as datagrams: each sees the other.
    let view = first
        .synchronize_waiting(0, 2, pose(0.5), &[], WAIT)
        .unwrap();
    assert!(view.players.iter().any(|(id, _)| *id == second.player_id));
    let view = second
        .synchronize_waiting(0, 2, pose(2.0), &[], WAIT)
        .unwrap();
    assert!(view.players.iter().any(|(id, _)| *id == first.player_id));
    // Voice, on the datagram lane of the same connection: the seat is the connection's.
    let bytes = heard_after(&first, &mut second, 1, 2.0);
    let frame = voice::relayed(&bytes).unwrap();
    assert_eq!(
        (frame.speaker, frame.heard, frame.speech),
        (
            first.player_id.get(),
            // Where the speaker is: their last state's place.
            Heard::Near {
                range: 30.0,
                at: [0.5, 0.0, 0.0],
            },
            &b"opus"[..]
        )
    );
    // A look at the server, from a connection of its own, pinned to the server's key.
    let address = server.local_addr().unwrap();
    let snapshot = romevi_link::inspect(address, Trust::Key(server.server_key()), "").unwrap();
    assert_eq!(snapshot.players.len(), 2);
    // And the server says what it is.
    let answer =
        romevi_link::discovery::exchange(address, Trust::Key(server.server_key()), "PUBLIC 1")
            .unwrap();
    assert!(answer.starts_with("SERVER 1 "), "{answer}");
}

/// What `listener` hears of `speaker`'s frame `sequence`, the listener standing `x` metres along
/// the first axis: its game takes datagrams while it synchronizes.
fn heard_after(speaker: &Connection, listener: &mut Connection, sequence: u32, x: f32) -> Vec<u8> {
    speaker
        .voice_lane()
        .send(&voice::speak(sequence, b"opus").unwrap())
        .unwrap();
    let until = Instant::now() + WAIT;
    loop {
        listener.synchronize(0, 10 + sequence, pose(x)).unwrap();
        if let Some(frame) = listener.voice_lane().take().pop() {
            return frame;
        }
        assert!(Instant::now() < until, "no voice came");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn voice_reaches_near_players_and_channels_over_quic() {
    let server = serve(4);
    server.set_voice(30.0).unwrap();
    let first = enter(&server, "first", 0.0);
    let mut second = enter(&server, "second", 2.0);
    let one = first.player_id.get();
    // Near, at the server's radius; then at a range a script gave the speaker.
    let frame = heard_after(&first, &mut second, 1, 2.0);
    assert_eq!(
        voice::relayed(&frame).unwrap().heard,
        Heard::Near {
            range: 30.0,
            at: [0.0; 3],
        }
    );
    server.shared.voice_talk(|talk| {
        assert!(talk.set_range("shout", 60.0));
        assert!(talk.set_player_range(one, Some("shout")));
    });
    let frame = heard_after(&first, &mut second, 2, 2.0);
    assert_eq!(
        voice::relayed(&frame).unwrap().heard,
        Heard::Near {
            range: 60.0,
            at: [0.0; 3],
        }
    );
    // Far apart, on one channel: a third game 900 m away.
    let mut third = enter(&server, "third", 900.0);
    let three = third.player_id.get();
    server.shared.voice_talk(|talk| {
        assert!(talk.join(one, "taxi", Membership::Talk));
        assert!(talk.join(three, "taxi", Membership::Listen));
    });
    let frame = heard_after(&first, &mut third, 3, 900.0);
    let frame = voice::relayed(&frame).unwrap();
    assert_eq!((frame.speaker, frame.heard), (one, Heard::Channel));
}

/// The next table of voice effects on a game's push stream, as the ids and drives in it.
fn next_effects(stream: &romevi_link::Listener) -> Vec<(u8, u8)> {
    use romevi_session::{Order, packet::ToClient};
    let until = Instant::now() + WAIT;
    loop {
        if let Some(Pushed::Packets(packets)) = stream.wait(Duration::from_millis(100)) {
            for packet in packets {
                if let ToClient::Order(Order::VoiceEffects(table)) = packet {
                    let drives = table.effects.iter();
                    return drives.map(|effect| (effect.id, effect.drive)).collect();
                }
            }
        }
        assert!(Instant::now() < until, "no voice effects came");
    }
}

#[test]
fn voice_effects_reach_every_game_and_a_frame_names_its_own() {
    use romevi_session::voice_effect::{NO_EFFECT, VoiceEffect};
    let server = serve(4);
    server.set_voice(30.0).unwrap();
    let define = |name: &str, drive: u8| {
        let effect = VoiceEffect {
            drive,
            ..VoiceEffect::neutral(NO_EFFECT)
        };
        let changed = server
            .shared
            .change_voice_effects(|effects| effects.define(name, effect).map(|()| true));
        assert_eq!(changed, Some(Ok(true)));
    };
    define("radio", 10);
    // Who joins after gets the table; a change reaches who is in; the last one gone, an empty one.
    let first = enter(&server, "first", 0.0);
    let stream = first.listen().unwrap();
    assert_eq!(next_effects(&stream), [(1, 10)]);
    define("phone", 20);
    assert_eq!(next_effects(&stream), [(1, 10), (2, 20)]);

    let mut second = enter(&server, "second", 900.0);
    let (one, two) = (first.player_id.get(), second.player_id.get());
    server.shared.voice_talk(|talk| {
        assert!(talk.join(one, "taxi", Membership::Talk));
        assert!(talk.join(two, "taxi", Membership::Listen));
        talk.effects.set_channel("taxi", Some("phone")).unwrap();
    });
    let frame = heard_after(&first, &mut second, 1, 900.0);
    let frame = voice::relayed(&frame).unwrap();
    assert_eq!((frame.heard, frame.effect), (Heard::Channel, 2));

    for (name, left) in [("radio", vec![(2, 20)]), ("phone", Vec::new())] {
        server
            .shared
            .change_voice_effects(|effects| Ok::<_, ()>(effects.remove(name)))
            .unwrap()
            .unwrap();
        assert_eq!(next_effects(&stream), left);
    }
}

/// A voice worker waiting on the lane hears a frame as it arrives, and the game's syncs still
/// get their views while it reads the connection's datagrams.
#[test]
fn a_voice_worker_waiting_on_the_lane_misses_no_view() {
    let server = serve(4);
    server.set_voice(30.0).unwrap();
    let first = enter(&server, "first", 0.0);
    let mut second = enter(&server, "second", 2.0);
    second
        .synchronize_waiting(0, 2, pose(2.0), &[], WAIT)
        .unwrap();
    let lane = second.voice_lane();
    let worker = thread::spawn(move || {
        let until = Instant::now() + WAIT;
        loop {
            let heard = lane
                .wait(Instant::now() + Duration::from_millis(100))
                .unwrap();
            if let Some(frame) = heard.into_iter().next() {
                return frame;
            }
            assert!(Instant::now() < until, "no voice came");
        }
    });
    // The game synchronizes while the worker waits: its views come all the same.
    for sequence in 3..6 {
        let view = second
            .synchronize_waiting(0, sequence, pose(2.0), &[], WAIT)
            .unwrap();
        assert!(view.players.iter().any(|(id, _)| *id == first.player_id));
    }
    let speaker = first.voice_lane();
    let mut sequence = 1;
    while !worker.is_finished() {
        speaker
            .send(&voice::speak(sequence, b"opus").unwrap())
            .unwrap();
        sequence += 1;
        second.synchronize(0, 10 + sequence, pose(2.0)).unwrap();
        thread::sleep(Duration::from_millis(10));
    }
    let frame = worker.join().unwrap();
    assert_eq!(
        voice::relayed(&frame).unwrap().speaker,
        first.player_id.get()
    );
}

#[test]
fn a_game_with_the_wrong_key_sends_nothing() {
    let server = serve(4);
    let address = server.local_addr().unwrap();
    let other = romevi_quic::Fingerprint::from_bytes([7; 32]);
    assert!(matches!(
        Connection::join_with_launcher(address, Trust::Key(other), "stranger", "", None, None),
        Err(Error::Identity)
    ));
    // Nothing reached the server's streams, and no seat was taken.
    thread::sleep(Duration::from_millis(100));
    assert_eq!(server.shared.stream_workers.load(Ordering::Acquire), 0);
    assert!(server.shared.lobby.lock().unwrap().seats.is_empty());
    // The right key, or any key on this PC, joins.
    let pinned = Trust::Key(server.server_key());
    assert!(Connection::join_with_launcher(address, pinned, "friend", "", None, None).is_ok());
    assert!(Connection::join(address, "local", "").is_ok());
}

#[test]
fn another_version_and_a_full_server_are_refused() {
    let server = serve(2);
    let address = server.local_addr().unwrap();
    let quic = romevi_link::connect(address, Trust::Loopback).unwrap();
    let mut wire = Wire::over(romevi_link::Stream::from(quic.open_bi(None).unwrap())).unwrap();
    wire.write(&format!("JOIN 16 {PLAYER_ROLE} old -")).unwrap();
    assert_eq!(wire.read().unwrap(), "ERROR version");
    let _a = Connection::join(address, "a", "").unwrap();
    let _b = Connection::join(address, "b", "").unwrap();
    assert!(matches!(
        Connection::join(address, "c", ""),
        Err(Error::Full)
    ));
}

#[test]
fn a_kick_a_ban_the_story_and_the_launcher_close_the_game_with_their_code() {
    let server = serve(8);
    // Kicked by the console: the game hears it within a second, with no request in flight.
    let kicked = enter(&server, "kicked", 0.0);
    let connection = seat_connection(&server, &kicked);
    server
        .shared
        .moderate(moderation::Command {
            source: 0,
            connection: 0,
            action: moderation::Action::Remove {
                target: kicked.player_id.get(),
                connection,
                removal: moderation::Removal::Kick,
                reason: crate::store::bans::Reason::parse("rude").unwrap(),
                length: None,
            },
        })
        .unwrap();
    // With the reason the console gave, shown to the player.
    let error = closed_within(&kicked, Duration::from_secs(1));
    assert!(
        matches!(&error, Error::Kicked(Some(text)) if text == "rude"),
        "{error}"
    );
    assert_eq!(error.to_string(), "You were removed from this server: rude");
    // Each removal's code reads as its own error.
    for (close, name) in [
        (Close::Banned, "banned"),
        (Close::Story, "story"),
        (Close::Launcher, "launcher"),
    ] {
        let game = enter(&server, name, 0.0);
        server
            .shared
            .hang_up(seat_connection(&server, &game), close);
        let error = closed_within(&game, Duration::from_secs(1));
        assert_eq!(error.code(), name, "{error}");
    }
    // A lease that ends closes the game that joined on it (code 4): it asks its launcher again.
    let leased = enter(&server, "leased", 0.0);
    server
        .shared
        .lobby
        .lock()
        .unwrap()
        .seats
        .get_mut(&leased.player_id)
        .unwrap()
        .link
        .launcher = Some("l1.lease".into());
    server.shared.lease_ended("l1.lease");
    assert!(matches!(
        closed_within(&leased, Duration::from_secs(1)),
        Error::Launcher
    ));
}

#[test]
fn a_stopping_server_closes_every_game_with_code_6() {
    let server = serve(4);
    let game = enter(&server, "player", 0.0);
    server.closer().close();
    let Error::Io(error) = closed_within(&game, Duration::from_secs(2)) else {
        panic!("not a lost connection");
    };
    assert!(
        matches!(Reason::of(&error), Some(Reason::Closed { code, .. }) if *code == u64::from(Close::Stopping.code())),
        "{error}"
    );
}

#[test]
fn a_seated_game_has_a_round_trip_and_a_player_who_is_not_here_has_none() {
    let server = serve(2);
    let game = enter(&server, "player", 0.0);
    assert!(server.shared.player_round_trip(game.player_id).is_some());
    let nobody = PlayerId::new(game.player_id.get() + 1000);
    assert_eq!(server.shared.player_round_trip(nobody), None);
}

#[test]
fn a_dropped_game_takes_its_seat_back_and_a_moved_one_keeps_it() {
    let server = serve(4);
    let mut game = enter(&server, "player", 0.0);
    let id = game.player_id;
    // The game moves to a new port (a new network): the same connection, the same seat.
    let before = seat_connection(&server, &game);
    game.rebind().unwrap();
    assert_eq!(game.snapshot().unwrap().players.len(), 1);
    game.synchronize_waiting(0, 2, pose(1.0), &[], WAIT)
        .unwrap();
    assert_eq!(seat_connection(&server, &game), before);
    // The connection is lost: the seat waits, and RESUME takes it back on a new one.
    server.shared.hang_up(before, Close::Left);
    assert!(matches!(
        closed_within(&game, Duration::from_secs(1)),
        Error::Io(_)
    ));
    assert!(game.snapshot().is_err());
    let until = Instant::now() + WAIT;
    while server.shared.lobby.lock().unwrap().seats[&id]
        .left
        .is_none()
    {
        assert!(Instant::now() < until, "the seat was not let go");
        thread::sleep(Duration::from_millis(5));
    }
    game.resume().unwrap();
    assert_eq!(game.player_id, id);
    assert_ne!(seat_connection(&server, &game), before);
    assert_eq!(game.snapshot().unwrap().players.len(), 1);
    game.report_loaded(0).unwrap();
    game.synchronize_waiting(0, 3, pose(1.0), &[], WAIT)
        .unwrap();
    // Taken back while the old connection still holds it: the old one is let go.
    let mut again = enter(&server, "again", 0.0);
    let old = seat_connection(&server, &again);
    again.resume().unwrap();
    assert_ne!(seat_connection(&server, &again), old);
    assert!(
        !server
            .shared
            .links
            .lock()
            .unwrap()
            .by_number
            .contains_key(&old)
    );
    assert_eq!(again.snapshot().unwrap().players.len(), 2);
    // Gone for longer than the grace time: the seat is freed, and the game must join again.
    let connection = seat_connection(&server, &game);
    server.shared.hang_up(connection, Close::Left);
    closed_within(&game, Duration::from_secs(1));
    let until = Instant::now() + WAIT;
    while server.shared.lobby.lock().unwrap().seats[&id]
        .left
        .is_none()
    {
        assert!(Instant::now() < until, "the seat was not let go");
        thread::sleep(Duration::from_millis(5));
    }
    server
        .shared
        .lobby
        .lock()
        .unwrap()
        .rewind_departures(Duration::from_secs(120));
    assert!(matches!(game.resume(), Err(Error::Key)));
}

#[test]
fn a_server_back_with_a_new_key_is_not_resumed() {
    let server = serve(4);
    let address = server.local_addr().unwrap();
    let mut game = enter(&server, "player", 0.0);
    drop(server);
    // The same port, another key (its db folder was lost).
    let until = Instant::now() + WAIT;
    let again = loop {
        match Server::bind(ServerOptions {
            listen: address,
            capacity: 4,
            key: String::new(),
        }) {
            Ok(server) => break server,
            Err(error) => {
                assert!(Instant::now() < until, "{error}");
                thread::sleep(Duration::from_millis(20));
            }
        }
    };
    again.serve_in_background();
    // The server that closed is a lost connection, not a removal.
    assert!(matches!(closed_within(&game, WAIT * 2), Error::Io(_)));
    assert!(matches!(game.resume(), Err(Error::Identity)));
    // Joined again with the key it has now: in its world, with a control stream in step.
    let mut game = enter(&again, "player", 0.0);
    assert_eq!(game.snapshot().unwrap().players.len(), 1);
}

#[test]
fn the_ninth_stream_of_a_connection_waits() {
    let server = serve(4);
    let quic = romevi_link::connect(server.local_addr().unwrap(), Trust::Loopback).unwrap();
    let open: Vec<_> = (0..8)
        .map(|_| quic.open_bi(Some(Instant::now() + WAIT)).unwrap())
        .collect();
    let ninth = quic.open_bi(Some(Instant::now() + Duration::from_millis(300)));
    assert!(matches!(&ninth, Err(error) if error.kind() == io::ErrorKind::TimedOut));
    drop(open);
}

#[test]
fn games_play_on_a_network_that_loses_and_reorders() {
    let network = MemoryNetwork::new(5);
    let address = "10.1.0.1:46060".parse().unwrap();
    let server = Server::bind_on(
        ServerOptions {
            listen: address,
            capacity: 4,
            key: String::new(),
        },
        network.link(address),
    );
    server.serve_in_background();
    let game = |port: u16, name: &str| {
        let endpoint = romevi_quic::Endpoint::client_on(
            network.link(([10, 1, 0, 2], port).into()),
            romevi_quic::Config::game(),
        )
        .unwrap();
        let quic = endpoint
            .connect(address, Trust::Key(server.server_key()))
            .unwrap();
        let mut game = Connection::join_over(quic, name, "").unwrap();
        game.report_loaded(0).unwrap();
        game
    };
    let mut first = game(50000, "first");
    let mut second = game(50001, "second");
    network.set_conditions(Conditions {
        loss: 0.10,
        reorder: 0.20,
        jitter: Duration::from_millis(20),
        delay: Duration::from_millis(5),
        ..Conditions::default()
    });
    // Requests still answer in order; views keep coming, each newer than the last.
    for sequence in 1..=20 {
        assert_eq!(first.snapshot().unwrap().players.len(), 2);
        let view = second
            .synchronize_waiting(0, sequence, pose(2.0), &[], WAIT)
            .unwrap();
        assert!(view.players.len() <= 2);
        first
            .synchronize_waiting(0, sequence, pose(sequence as f32), &[], WAIT)
            .unwrap();
    }
    assert!(network.traffic().dropped > 0);
    // The second player saw the first move.
    let view = second
        .synchronize_waiting(0, 21, pose(2.0), &[], WAIT)
        .unwrap();
    assert!(
        view.players.iter().any(|(id, pose)| *id == first.player_id
            && pose.is_some_and(|pose| pose.position()[0] > 1.0))
    );
}

#[test]
fn a_launcher_asks_signs_in_and_holds_its_lease_on_one_connection() {
    // The launcher opens PUBLIC, AUTH and LAUNCHER as streams of one connection, and keeps the
    // lease's stream open while it lives.
    let server = serve(4);
    let quic = romevi_link::connect(
        server.local_addr().unwrap(),
        Trust::Key(server.server_key()),
    )
    .unwrap();
    let ask = |line: &str| {
        let mut wire = Wire::over(romevi_link::Stream::from(
            quic.open_bi(Some(Instant::now() + WAIT)).unwrap(),
        ))
        .unwrap();
        wire.write(line).unwrap();
        (wire.read().unwrap(), wire)
    };
    let (public, _) = ask("PUBLIC 1");
    assert!(public.starts_with("SERVER 1 "), "{public}");
    let (auth, _) = ask("AUTH 1 x");
    assert!(auth.starts_with("ERROR "), "{auth}");
    let (lease, held) = ask("LAUNCHER 1 x y z");
    assert!(!lease.is_empty());
    // With the lease's stream still open, the connection answers more.
    let (again, _) = ask("PUBLIC 1");
    assert!(again.starts_with("SERVER 1 "), "{again}");
    drop(held);
}

/// A file of a running page that the server serves (`BLOB`): its name.
fn serve_blob(server: &Server, bytes: Vec<u8>) -> String {
    let name = romevi_session::resource::hash(&bytes);
    let mut blobs = server.shared.blobs.write().unwrap();
    let mut all = (**blobs).clone();
    all.insert(name.clone(), Arc::new(bytes));
    *blobs = Arc::new(all);
    name
}

/// Bytes no text transfer would survive, `size` of them.
fn noise(size: usize) -> Vec<u8> {
    (0..size as u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect()
}

/// The longest a game waited for a request's answer (`POLL`), a push (an order from the server)
/// and a view, over `rounds` rounds.
fn waits(
    server: &Server,
    game: &mut Connection,
    pushed: &romevi_link::Listener,
    rounds: u32,
    first_sequence: u32,
) -> [Duration; 3] {
    let mut longest = [Duration::ZERO; 3];
    for round in 0..rounds {
        let started = Instant::now();
        assert_eq!(game.snapshot().unwrap().players.len(), 1);
        longest[0] = longest[0].max(started.elapsed());
        let started = Instant::now();
        server
            .shared
            .set_player_health(game.player_id, 120.0 + round as f32)
            .unwrap();
        loop {
            match pushed.wait(WAIT) {
                Some(Pushed::Packets(packets))
                    if packets.iter().any(|packet| {
                        matches!(
                            packet,
                            romevi_session::packet::ToClient::Order(romevi_session::Order::Damage(
                                _
                            ))
                        )
                    }) =>
                {
                    break;
                }
                Some(Pushed::Closed(error)) => panic!("the push stream ended: {error}"),
                None => panic!("nothing was pushed"),
                Some(_) => {}
            }
        }
        longest[1] = longest[1].max(started.elapsed());
        let started = Instant::now();
        game.synchronize_waiting(0, first_sequence + round, pose(round as f32), &[], WAIT)
            .unwrap();
        longest[2] = longest[2].max(started.elapsed());
    }
    longest
}

#[test]
fn a_page_downloads_on_its_own_stream_and_holds_up_no_request_push_or_view() {
    let server = serve(4);
    let mut game = enter(&server, "player", 0.0);
    let pushed = game.listen().unwrap();
    // The largest file a page may have.
    let size = romevi_session::nui::MAX_FILE;
    let bytes = noise(size);
    let name = serve_blob(&server, bytes.clone());
    // With nothing else on the connection: every kind of round trip made once, then measured.
    waits(&server, &mut game, &pushed, 2, 2);
    let quiet = waits(&server, &mut game, &pushed, 5, 4);

    // The page downloads again and again on its stream until the measuring is done.
    let mut files = game.files().unwrap();
    let pieces = Arc::new(AtomicUsize::new(0));
    let done = Arc::new(AtomicBool::new(false));
    let downloader = {
        let (pieces, done) = (Arc::clone(&pieces), Arc::clone(&done));
        thread::spawn(move || {
            let mut whole = 0;
            while !done.load(Ordering::Acquire) {
                let mut got = Vec::with_capacity(size);
                while got.len() < size {
                    got.extend(files.blob_chunk(&name, size, got.len()).unwrap());
                    pieces.fetch_add(1, Ordering::AcqRel);
                }
                assert!(got == bytes, "the file came changed");
                whole += 1;
            }
            whole
        })
    };
    let until = Instant::now() + WAIT;
    while pieces.load(Ordering::Acquire) == 0 {
        assert!(Instant::now() < until, "the download did not start");
        thread::sleep(Duration::from_millis(1));
    }
    let before = pieces.load(Ordering::Acquire);
    let busy = waits(&server, &mut game, &pushed, 10, 9);
    let during = pieces.load(Ordering::Acquire) - before;
    done.store(true, Ordering::Release);
    assert!(downloader.join().unwrap() >= 1);
    // The download went on the whole time, and nothing waited much longer than it did alone.
    // (The bound is loose: a slow machine is slow both times; what it rules out is waiting for
    // a page's pieces, which take seconds here.)
    assert!(during >= 2, "only {during} pieces came while measuring");
    for ((what, quiet), busy) in ["an answer", "a push", "a view"]
        .iter()
        .zip(quiet)
        .zip(busy)
    {
        let bound = quiet * 4 + Duration::from_millis(750);
        assert!(
            busy <= bound,
            "{what} took {busy:?} during the download, {quiet:?} without"
        );
    }
}

#[test]
fn the_files_stream_is_the_seats_one_at_a_time_and_keeps_the_limits() {
    let server = serve(4);
    let address = server.local_addr().unwrap();
    let name = serve_blob(&server, noise(3 * romevi_session::nui::BLOB_CHUNK));
    // A connection without a seat has no files.
    let stranger = romevi_link::connect(address, Trust::Loopback).unwrap();
    let open = |quic: &romevi_quic::Connection| {
        romevi_session::Files::over(
            Wire::over(romevi_link::Stream::from(
                quic.open_bi(Some(Instant::now() + WAIT)).unwrap(),
            ))
            .unwrap(),
        )
    };
    assert!(matches!(open(&stranger), Err(Error::Key)));

    // A game's control stream, by hand: page files are not asked for there any more.
    let quic = romevi_link::connect(address, Trust::Loopback).unwrap();
    let mut control = Wire::over(romevi_link::Stream::from(
        quic.open_bi(Some(Instant::now() + WAIT)).unwrap(),
    ))
    .unwrap();
    control
        .write(&format!("JOIN {VERSION} {PLAYER_ROLE} player -"))
        .unwrap();
    assert!(control.read().unwrap().starts_with("JOINED "));
    for frame in [format!("BLOB {name} 0"), "UI hud".to_owned()] {
        control.write(&frame).unwrap();
        assert_eq!(control.read().unwrap(), "ERROR frame", "{frame}");
    }
    control.write("POLL").unwrap();
    assert!(control.read().unwrap().starts_with("STATE "));
    // Another version, or more after the version, is refused.
    for (line, answer) in [
        ("FILES 16".to_owned(), "ERROR version"),
        (format!("FILES {VERSION} x"), "ERROR bad-frame"),
    ] {
        let mut wire = Wire::over(romevi_link::Stream::from(
            quic.open_bi(Some(Instant::now() + WAIT)).unwrap(),
        ))
        .unwrap();
        wire.write(&line).unwrap();
        assert_eq!(wire.read().unwrap(), answer);
    }

    // One files stream at a time; when it ends, another may open.
    let mut files = open(&quic).unwrap();
    assert!(matches!(open(&quic), Err(Error::BadFrame)));
    assert!(
        files
            .ui("hud")
            .is_err_and(|error| matches!(error, Error::Resource))
    );
    // A piece is at most `BLOB_CHUNK`, and requests keep the control stream's gap.
    let size = 3 * romevi_session::nui::BLOB_CHUNK;
    let started = Instant::now();
    assert_eq!(files.blob(&name, size).unwrap().len(), size);
    let requests = 4;
    for _ in 1..requests {
        files.blob_chunk(&name, size, 0).unwrap();
    }
    assert!(started.elapsed() >= MIN_REQUEST_GAP * (3 + requests - 1));
    // A file no running page has is not served, whatever its hash.
    assert!(matches!(
        files.blob_chunk(&"0".repeat(64), 10, 0),
        Err(Error::Resource)
    ));
    drop(files);
    let until = Instant::now() + WAIT;
    let mut files = loop {
        match open(&quic) {
            Ok(files) => break files,
            Err(Error::BadFrame) => {
                assert!(Instant::now() < until, "the first files stream never ended");
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("{error}"),
        }
    };
    assert_eq!(
        files.blob_chunk(&name, size, 0).unwrap().len(),
        romevi_session::nui::BLOB_CHUNK
    );

    // A seat taken back on another connection: the old connection's files stream ends, and the
    // new connection opens its own.
    let mut game = enter(&server, "taken", 0.0);
    let mut old = game.files().unwrap();
    assert!(old.blob_chunk(&name, size, 0).is_ok());
    game.resume().unwrap();
    assert!(old.blob_chunk(&name, size, 0).is_err());
    let mut new = game.files().unwrap();
    assert!(new.blob_chunk(&name, size, 0).is_ok());
}

#[test]
fn a_page_downloads_whole_on_a_network_that_loses_and_reorders() {
    let network = MemoryNetwork::new(11);
    let address = "10.1.0.1:46060".parse().unwrap();
    let server = Server::bind_on(
        ServerOptions {
            listen: address,
            capacity: 4,
            key: String::new(),
        },
        network.link(address),
    );
    server.serve_in_background();
    let size = 4 * romevi_session::nui::BLOB_CHUNK + 1;
    let bytes = noise(size);
    let name = serve_blob(&server, bytes.clone());
    let endpoint = romevi_quic::Endpoint::client_on(
        network.link(([10, 1, 0, 2], 50000).into()),
        romevi_quic::Config::game(),
    )
    .unwrap();
    let quic = endpoint
        .connect(address, Trust::Key(server.server_key()))
        .unwrap();
    let mut game = Connection::join_over(quic, "player", "").unwrap();
    game.report_loaded(0).unwrap();
    let mut files = game.files().unwrap();
    network.set_conditions(Conditions {
        loss: 0.10,
        reorder: 0.20,
        jitter: Duration::from_millis(20),
        delay: Duration::from_millis(5),
        ..Conditions::default()
    });
    let downloader = thread::spawn(move || files.blob(&name, size));
    // Requests and views keep coming while it downloads, and the file arrives whole.
    let mut sequence = 1;
    while !downloader.is_finished() || sequence <= 3 {
        assert_eq!(game.snapshot().unwrap().players.len(), 1);
        game.synchronize_waiting(0, sequence, pose(sequence as f32), &[], WAIT)
            .unwrap();
        sequence += 1;
    }
    assert!(downloader.join().unwrap().unwrap() == bytes);
    assert!(network.traffic().dropped > 0);
}
