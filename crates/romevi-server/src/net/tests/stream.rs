// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's handlers over a byte stream that is not a QUIC stream (`romevi_link::memory`):
//! every conversation is a stream whose first line says what it is, whatever carries it. The
//! streams of one [`Link`] are those of one connection.
use super::*;
use romevi_link::memory::{self, Pipe};
use romevi_session::{
    datagram::{self, MOTION, Packet, voice},
    discovery::{self, Info},
    parse_snapshot,
    state::Sync,
};

fn server() -> Server {
    Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

/// A connection made of in-memory streams.
fn connection() -> Arc<Link> {
    Arc::new(Link::new(None))
}

/// A new in-memory stream of `link` to the server.
fn open_raw(server: &Server, link: &Arc<Link>) -> (Pipe, thread::JoinHandle<Result<(), Error>>) {
    let (ours, theirs) = memory::pipe();
    let shared = Arc::clone(&server.shared);
    let link = Arc::clone(link);
    let side = thread::spawn(move || shared.serve_wire(Wire::over(theirs)?, &link));
    (ours, side)
}

fn open(server: &Server, link: &Arc<Link>) -> (Wire<Pipe>, thread::JoinHandle<Result<(), Error>>) {
    let (ours, side) = open_raw(server, link);
    (Wire::over(ours).unwrap(), side)
}

/// `JOINED <id> <token>`, read.
fn joined(frame: &str) -> (u64, String) {
    let fields: Vec<&str> = frame.split_whitespace().collect();
    assert_eq!(fields.first(), Some(&"JOINED"), "{frame}");
    (fields[1].parse().unwrap(), fields[2].to_owned())
}

fn ended_quietly(side: thread::JoinHandle<Result<(), Error>>) {
    assert!(matches!(
        side.join().unwrap(),
        Err(Error::Io(error)) if error.kind() == io::ErrorKind::UnexpectedEof
    ));
}

#[test]
fn a_look_at_the_server_works_over_any_stream() {
    let server = server();
    let link = connection();
    let (mut wire, side) = open(&server, &link);
    wire.write("PUBLIC 1").unwrap();
    let answer = wire.read().unwrap();
    let info: Info = discovery::decode(answer.strip_prefix("SERVER 1 ").unwrap()).unwrap();
    assert!(info.valid());
    assert_eq!((info.protocol.as_str(), info.capacity), (VERSION, 4));
    side.join().unwrap().unwrap();

    let (mut wire, side) = open(&server, &link);
    wire.write(&format!("INSPECT {VERSION} -")).unwrap();
    assert!(
        parse_snapshot(&wire.read().unwrap())
            .unwrap()
            .players
            .is_empty()
    );
    side.join().unwrap().unwrap();

    let (mut wire, side) = open(&server, &link);
    wire.write("INSPECT 1 -").unwrap();
    assert_eq!(wire.read().unwrap(), "ERROR version");
    side.join().unwrap().unwrap();
}

#[test]
fn a_game_plays_over_in_memory_streams() {
    let server = server();
    let link = connection();
    // A push stream before the seat: nothing to listen for.
    let (mut push, pushing) = open(&server, &link);
    push.write(&format!("LISTEN {VERSION}")).unwrap();
    assert_eq!(push.read().unwrap(), "ERROR key");
    pushing.join().unwrap().unwrap();

    let (mut session, side) = open(&server, &link);
    session
        .write(&format!("JOIN {VERSION} {PLAYER_ROLE} alpha -"))
        .unwrap();
    let (id, token) = joined(&session.read().unwrap());

    session.write("POLL").unwrap();
    let roster = parse_snapshot(&session.read().unwrap()).unwrap();
    assert_eq!(roster.players.len(), 1);
    assert_eq!(roster.players[0].id.get(), id);
    session
        .write(&format!("LOADED {} {FREE_ROAM}", roster.world_epoch))
        .unwrap();
    assert_eq!(session.read().unwrap(), "OK");
    // Motion is not a frame any more (datagrams carry it), nor are the old upkeep frames.
    for gone in ["SYNC 1", "DATAGRAM", "KEEPALIVE"] {
        session.write(gone).unwrap();
        assert!(session.read().unwrap().starts_with("ERROR "), "{gone}");
    }

    // A second control stream on the same connection is refused.
    let (mut second, seconding) = open(&server, &link);
    second
        .write(&format!("JOIN {VERSION} {PLAYER_ROLE} beta -"))
        .unwrap();
    assert_eq!(second.read().unwrap(), "ERROR bad-frame");
    seconding.join().unwrap().unwrap();

    // The push stream, on a stream of its own: the seat is the connection's.
    let (mut push, pushing) = open(&server, &link);
    push.write(&format!("LISTEN {VERSION} {token}")).unwrap();
    assert_eq!(push.read().unwrap(), "ERROR bad-frame");
    pushing.join().unwrap().unwrap();
    let (mut push, pushing) = open(&server, &link);
    push.write(&format!("LISTEN {VERSION}")).unwrap();
    assert_eq!(push.read().unwrap(), "LISTENING");

    // A sync and its view, as datagrams of the seat's connection.
    let sync = Sync {
        epoch: roster.world_epoch,
        sequence: 1,
        ack: 0,
        base: 0,
        sample: None,
        reports: Vec::new(),
    }
    .encode(None);
    let datagram = |sequence| {
        datagram::encode(&Packet {
            lane: MOTION,
            response: false,
            sequence,
            part: 0,
            count: 1,
            payload: &sync,
        })
        .unwrap()
    };
    let member = Requester {
        id: PlayerId::new(id),
        connection: server.shared.lobby.lock().unwrap().seats[&PlayerId::new(id)].connection,
    };
    let now = Instant::now();
    let parts = server
        .shared
        .datagram_answer(&member, &datagram(1), now)
        .unwrap();
    assert!(!parts.is_empty());
    let first = datagram::decode(&parts[0]).unwrap();
    assert!(first.response);
    assert_eq!((first.lane, first.sequence), (MOTION, 1));

    // The session stream ends: the seat is kept, and taken back on a new connection.
    drop(session);
    ended_quietly(side);
    {
        let lobby = server.shared.lobby.lock().unwrap();
        assert!(lobby.seats[&PlayerId::new(id)].left.is_some());
    }
    let other = connection();
    let (mut session, side) = open(&server, &other);
    session.write(&format!("RESUME {VERSION} {token}")).unwrap();
    let (again, renewed) = joined(&session.read().unwrap());
    assert_eq!(again, id);
    assert_ne!(renewed, token);
    // The old push stream's seat is held on another connection now: it ends.
    drop(push);
    let _ = pushing.join().unwrap();
    // And the old connection's datagrams no longer act for it.
    assert!(matches!(
        server
            .shared
            .datagram_answer(&member, &datagram(2), now + Duration::from_secs(1)),
        Err(Error::Key)
    ));
    drop(session);
    ended_quietly(side);
}

#[test]
fn speech_needs_voice_a_seat_with_a_position_and_a_well_formed_frame() {
    let server = server();
    let link = connection();
    let (mut session, side) = open(&server, &link);
    session
        .write(&format!("JOIN {VERSION} {PLAYER_ROLE} alpha -"))
        .unwrap();
    let (id, _) = joined(&session.read().unwrap());
    let member = Requester {
        id: PlayerId::new(id),
        connection: server.shared.lobby.lock().unwrap().seats[&PlayerId::new(id)].connection,
    };
    let now = Instant::now();
    let frame = voice::speak(1, b"opus").unwrap();
    let speech = datagram::decode(&frame).unwrap();
    // Voice is off: refused, and scripts change nothing.
    assert!(server.shared.voice_datagram(&member, &speech, now).is_err());
    assert!(
        server
            .shared
            .voice_talk(|talk| talk.set_range("whisper", 2.0))
            .is_none()
    );
    server.set_voice(30.0).unwrap();
    assert_eq!(
        server
            .shared
            .voice_talk(|talk| talk.set_range("whisper", 2.0)),
        Some(true)
    );
    // Not in the world yet: no position to speak from.
    assert!(matches!(
        server.shared.voice_datagram(&member, &speech, now),
        Err(Error::Rate)
    ));
    // A sync is not speech; nor is a frame going down.
    let sync = datagram::encode(&Packet {
        lane: MOTION,
        response: false,
        sequence: 1,
        part: 0,
        count: 1,
        payload: b"sync",
    })
    .unwrap();
    let down = voice::relay(&voice::Relayed {
        speaker: id,
        heard: voice::Heard::Channel,
        sequence: 1,
        volume: voice::DEFAULT_VOLUME,
        effect: romevi_session::voice_effect::NO_EFFECT,
        recordable: false,
        speech: b"opus",
    })
    .unwrap();
    for bytes in [sync, down] {
        let packet = datagram::decode(&bytes).unwrap();
        assert!(matches!(
            server.shared.voice_datagram(&member, &packet, now),
            Err(Error::BadFrame)
        ));
    }
    // Another connection's seat: the key is wrong.
    let stranger = Requester {
        id: PlayerId::new(id),
        connection: member.connection + 1,
    };
    assert!(matches!(
        server.shared.voice_datagram(&stranger, &speech, now),
        Err(Error::Key)
    ));
    drop(session);
    ended_quietly(side);
}

#[test]
fn an_oversized_push_or_line_ends_the_stream_and_requests_keep_their_gap() {
    let server = server();
    let (mut session, side) = open(&server, &connection());
    session
        .write(&format!("JOIN {VERSION} {PLAYER_ROLE} alpha -"))
        .unwrap();
    joined(&session.read().unwrap());
    // Requests are spaced at least MIN_REQUEST_GAP apart.
    let started = Instant::now();
    for _ in 0..5 {
        session.write("POLL").unwrap();
        session.read().unwrap();
    }
    assert!(started.elapsed() >= MIN_REQUEST_GAP * 4);
    // A PUSH larger than a packet may be: refused, and the stream ends.
    session
        .write(&format!("PUSH {}", romevi_session::packet::MAX_PACKET + 1))
        .unwrap();
    assert_eq!(session.read().unwrap(), "ERROR bad-frame");
    side.join().unwrap().unwrap();
    // A line longer than a frame may be: the stream ends.
    let (ours, side) = open_raw(&server, &connection());
    let mut raw = ours;
    let line = format!("{}\n", "a".repeat(romevi_session::FRAME_LIMIT + 1));
    let _ = std::io::Write::write_all(&mut raw, line.as_bytes());
    assert!(side.join().unwrap().is_err());
}

#[test]
fn a_push_stream_too_far_behind_ends_and_its_queue_takes_no_more() {
    use crate::{resources::service::push_channel, world::decisions::Outgoing};
    let server = server();
    let (sender, pushed) = push_channel();
    let mut taken = 0;
    while sender.send(Outgoing::World).is_ok() {
        taken += 1;
    }
    assert!(taken > 0);
    let (ours, theirs) = memory::pipe();
    let mut wire = Wire::over(theirs).unwrap();
    let ended = server
        .shared
        .serve_pushes(&mut wire, PlayerId::new(1), 1, &pushed);
    assert!(matches!(
        ended,
        Err(Error::Io(error)) if error.kind() == io::ErrorKind::TimedOut
    ));
    // It ended at its first look at what waits, right after the stream opened.
    drop(wire);
    let mut game = Wire::over(ours).unwrap();
    assert_eq!(game.read().unwrap(), "LISTENING");
}
