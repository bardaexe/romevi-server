// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The capture stream over in-memory streams: only a seat's, only parts of the recordings the
//! server ordered from it, and only what a recording of its kind writes.
use super::*;
use crate::resources::recordings::{Table, lock};
use romevi_link::memory::{self, Pipe};
use romevi_session::capture::Kind;

fn server() -> Server {
    Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

fn open(server: &Server, link: &Arc<Link>) -> (Wire<Pipe>, thread::JoinHandle<Result<(), Error>>) {
    let (ours, theirs) = memory::pipe();
    let shared = Arc::clone(&server.shared);
    let link = Arc::clone(link);
    let side = thread::spawn(move || shared.serve_wire(Wire::over(theirs)?, &link));
    (Wire::over(ours).unwrap(), side)
}

/// An Ogg page of 10 bytes of body.
fn page() -> Vec<u8> {
    let mut bytes = b"OggS".to_vec();
    bytes.resize(26, 0);
    bytes.push(1);
    bytes.push(10);
    bytes.extend_from_slice(&[7; 10]);
    bytes
}

/// A folder of recordings for one test, removed afterwards.
struct Folder(std::path::PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_capture_stream_keeps_only_the_seats_ordered_recordings() {
    let server = server();
    let link = Arc::new(Link::new(None));
    let (mut capture, side) = open(&server, &link);
    capture.write(&format!("CAPTURE {VERSION}")).unwrap();
    assert_eq!(capture.read().unwrap(), "ERROR key", "no seat yet");
    side.join().unwrap().unwrap();

    let (mut session, _playing) = open(&server, &link);
    session
        .write(&format!("JOIN {VERSION} {PLAYER_ROLE} alpha -"))
        .unwrap();
    let joined = session.read().unwrap();
    let id: u64 = joined.split_whitespace().nth(1).unwrap().parse().unwrap();
    let (mut capture, side) = open(&server, &link);
    capture.write("CAPTURE 1").unwrap();
    assert_eq!(capture.read().unwrap(), "ERROR version");
    side.join().unwrap().unwrap();
    let (mut capture, side) = open(&server, &link);
    capture.write(&format!("CAPTURE {VERSION}")).unwrap();
    assert_eq!(
        capture.read().unwrap(),
        "ERROR resource",
        "no resources run"
    );
    side.join().unwrap().unwrap();

    let folder =
        Folder(std::env::temp_dir().join(format!("romevi-capture-stream-{}", std::process::id())));
    let table = Table::new(folder.0.clone(), Default::default());
    let shared = Arc::new(Mutex::new(table));
    assert!(server.shared.recordings.set(Arc::clone(&shared)).is_ok());
    let now = Instant::now();
    lock(&shared)
        .begin((5, id, Kind::Microphone), "voicemail", "hi", now)
        .unwrap();
    lock(&shared).started(id, 5);

    let (mut capture, side) = open(&server, &link);
    capture.write(&format!("CAPTURE {VERSION}")).unwrap();
    assert_eq!(capture.read().unwrap(), "CAPTURE");
    let part = page();
    capture
        .write_with_bytes(&format!("PART 6 {}", part.len()), &part)
        .unwrap();
    capture
        .write_with_bytes(&format!("PART 5 {}", part.len()), &part)
        .unwrap();
    capture.write_with_bytes("PART 5 3", b"bad").unwrap();
    // A second capture stream on the same connection is refused while the first is open.
    let (mut second, seconding) = open(&server, &link);
    second.write(&format!("CAPTURE {VERSION}")).unwrap();
    assert_eq!(second.read().unwrap(), "ERROR bad-frame");
    seconding.join().unwrap().unwrap();
    drop(capture);
    assert!(side.join().unwrap().is_err(), "the stream ended");
    assert_eq!(
        lock(&shared)
            .progress("voicemail", 5)
            .map(|(bytes, _)| bytes),
        Some(part.len() as u64),
        "the part of the ordered recording only"
    );
    let (stops, _) = lock(&shared).due(now);
    assert_eq!(stops, [(id, 5)], "the broken part ended it");
}
