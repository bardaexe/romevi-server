// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The voice stream's refusals, over in-memory streams of one connection.
use std::{sync::Arc, thread};

use crate::{Server, ServerOptions, net::Link};
use romevi_link::memory::{self, Pipe};
use romevi_session::{Error, PLAYER_ROLE, VERSION, Wire};

fn server() -> Server {
    Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

/// A new in-memory stream of `link` to the server, and the server's side of it.
fn open(server: &Server, link: &Arc<Link>) -> (Wire<Pipe>, thread::JoinHandle<Result<(), Error>>) {
    let (ours, theirs) = memory::pipe();
    let shared = Arc::clone(&server.shared);
    let link = Arc::clone(link);
    let side = thread::spawn(move || shared.serve_wire(Wire::over(theirs)?, &link));
    (Wire::over(ours).unwrap(), side)
}

/// Joins on a control stream of `link`: the session and its token.
fn join(
    server: &Server,
    link: &Arc<Link>,
    name: &str,
) -> (Wire<Pipe>, thread::JoinHandle<Result<(), Error>>, String) {
    let (mut session, side) = open(server, link);
    session
        .write(&format!("JOIN {VERSION} {PLAYER_ROLE} {name} -"))
        .unwrap();
    let joined = session.read().unwrap();
    let fields: Vec<&str> = joined.split_whitespace().collect();
    assert_eq!(fields.first(), Some(&"JOINED"), "{joined}");
    (session, side, fields[2].to_owned())
}

/// What the server answers to the voice hello `hello` on `link`; the stream then ends.
fn refused(server: &Server, link: &Arc<Link>, hello: &str) -> String {
    let (mut voice, side) = open(server, link);
    voice.write(hello).unwrap();
    let answer = voice.read().unwrap();
    side.join().unwrap().unwrap();
    answer
}

#[test]
fn voice_refuses_bad_hellos_and_a_server_without_voice() {
    let server = server();
    let link = Arc::new(Link::new(None));
    let (_session, _side, _) = join(&server, &link, "alpha");
    // A valid seat, but voice is off.
    assert_eq!(
        refused(&server, &link, &format!("VOICEJOIN {VERSION}")),
        "ERROR voice-off"
    );
    server.set_voice(30.0).unwrap();
    assert!(server.set_voice(30.0).is_err());
    assert_eq!(refused(&server, &link, "VOICEJOIN 17"), "ERROR version");
    assert_eq!(
        refused(&server, &link, &format!("VOICEJOIN {VERSION} extra")),
        "ERROR frame"
    );
    assert_eq!(refused(&server, &link, "VOICEJOIN"), "ERROR frame");
    // Another connection holds no seat.
    let stranger = Arc::new(Link::new(None));
    assert_eq!(
        refused(&server, &stranger, &format!("VOICEJOIN {VERSION}")),
        "ERROR key"
    );
}

#[test]
fn voice_ends_when_the_seat_moves_to_another_connection() {
    let server = server();
    server.set_voice(30.0).unwrap();
    let link = Arc::new(Link::new(None));
    let (session, side, token) = join(&server, &link, "alpha");
    let (mut voice, voicing) = open(&server, &link);
    voice.write(&format!("VOICEJOIN {VERSION}")).unwrap();
    assert!(voice.read().unwrap().starts_with("VOICEJOINED "));
    voice.write("VOICES").unwrap();
    assert_eq!(voice.read().unwrap(), "ERROR voice-position");

    // The game's control stream ends and the seat is taken back on a new connection.
    drop(session);
    let _ = side.join().unwrap();
    let other = Arc::new(Link::new(None));
    let (mut resumed, resuming) = open(&server, &other);
    resumed.write(&format!("RESUME {VERSION} {token}")).unwrap();
    assert!(resumed.read().unwrap().starts_with("JOINED "));

    voice.write("VOICES").unwrap();
    assert_eq!(voice.read().unwrap(), "ERROR key");
    voicing.join().unwrap().unwrap();
    drop(resumed);
    let _ = resuming.join().unwrap();
}
