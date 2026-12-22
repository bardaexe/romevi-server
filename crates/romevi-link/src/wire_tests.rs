// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A [`romevi_session::Wire`] over the in-memory pipe.

use crate::memory;
use romevi_session::{Error, FRAME_LIMIT, FRAME_TIMEOUT, ROSTER_LIMIT, Wire};
use std::{
    io::{self, Write},
    time::{Duration, Instant},
};

#[test]
fn frames_and_raw_bytes_cross_an_in_memory_stream() {
    let (ours, theirs) = memory::pipe();
    let payload: Vec<u8> = (0..=255u8).cycle().take(70_000).collect();
    let sent = payload.clone();
    let side = std::thread::spawn(move || {
        let mut wire = Wire::over(theirs).unwrap();
        assert_eq!(wire.read().unwrap(), "BLOB x 0");
        wire.write_with_bytes(&format!("DATA {}", sent.len()), &sent)
            .unwrap();
        wire.write("OK").unwrap();
        assert_eq!(wire.read().unwrap(), "BLOB y 0");
        wire.write("ERROR resource").unwrap();
    });
    let mut wire = Wire::over(ours).unwrap();
    wire.write("BLOB x 0").unwrap();
    assert_eq!(wire.read_data().unwrap(), payload);
    assert_eq!(wire.read().unwrap(), "OK");
    wire.write("BLOB y 0").unwrap();
    assert!(matches!(wire.read_data(), Err(Error::Resource)));
    side.join().unwrap();
    // The other end is gone: the stream ended.
    assert!(matches!(
        wire.read(),
        Err(Error::Io(error)) if error.kind() == io::ErrorKind::UnexpectedEof
    ));
}

#[test]
fn a_frame_too_long_or_not_ascii_is_refused() {
    let (ours, theirs) = memory::pipe();
    let mut wire = Wire::over(ours).unwrap();
    let mut raw = theirs;
    raw.write_all(&vec![b'a'; FRAME_LIMIT + 1]).unwrap();
    raw.write_all(b"\n").unwrap();
    assert!(matches!(wire.read(), Err(Error::BadFrame)));
    assert!(matches!(
        wire.write(&"a".repeat(FRAME_LIMIT + 1)),
        Err(Error::BadFrame)
    ));
    assert!(matches!(wire.write("two\nlines"), Err(Error::BadFrame)));
    assert!(matches!(wire.write("ünicode"), Err(Error::BadFrame)));
}

/// The roster may be longer than a frame: it is written and read within its own limit, and a
/// frame past that limit is refused.
#[test]
fn a_roster_is_read_within_its_own_limit() {
    let (ours, theirs) = memory::pipe();
    let long = "a".repeat(ROSTER_LIMIT);
    let sent = long.clone();
    let side = std::thread::spawn(move || {
        let mut wire = Wire::over(theirs).unwrap();
        wire.write_within(&sent, ROSTER_LIMIT).unwrap();
        assert!(matches!(
            wire.write_within(&"a".repeat(ROSTER_LIMIT + 1), ROSTER_LIMIT),
            Err(Error::BadFrame)
        ));
    });
    let mut wire = Wire::over(ours).unwrap();
    assert_eq!(wire.read_within(ROSTER_LIMIT).unwrap(), long);
    side.join().unwrap();
}

#[test]
fn the_next_request_is_waited_for_without_a_limit() {
    let (ours, theirs) = memory::pipe();
    let mut wire = Wire::over(ours).unwrap();
    let side = std::thread::spawn(move || {
        let mut raw = theirs;
        std::thread::sleep(FRAME_TIMEOUT + Duration::from_millis(500));
        raw.write_all(b"POLL\n").unwrap();
        raw
    });
    assert_eq!(wire.read_next().unwrap(), "POLL");
    drop(side.join().unwrap());
    assert!(matches!(
        wire.read_next(),
        Err(Error::Io(error)) if error.kind() == io::ErrorKind::UnexpectedEof
    ));
}

#[test]
fn a_silent_stream_times_out_within_a_frame() {
    let (ours, _theirs) = memory::pipe();
    let mut wire = Wire::over(ours).unwrap();
    let started = Instant::now();
    assert!(matches!(
        wire.read(),
        Err(Error::Io(error)) if error.kind() == io::ErrorKind::TimedOut
    ));
    let waited = started.elapsed();
    assert!(
        waited >= FRAME_TIMEOUT && waited < FRAME_TIMEOUT * 2,
        "{waited:?}"
    );
}

/// A join a resource holds: every `HELD` line reaches the caller in order, then the seat; a
/// refusal after a hold ends the join with its text.
#[test]
fn held_lines_come_before_the_seat_or_the_refusal() {
    let token = "0123456789abcdef0123456789ABCDEF";
    let (ours, theirs) = memory::pipe();
    let side = std::thread::spawn(move || {
        let mut wire = Wire::over(theirs).unwrap();
        assert!(wire.read().unwrap().starts_with("JOIN "));
        wire.write("HELD - Checking your account...").unwrap();
        wire.write("HELD 500 Position 2 of 4").unwrap();
        wire.write(&format!("JOINED 9 {token}")).unwrap();
    });
    let mut wire = Wire::over(ours).unwrap();
    let mut heard = Vec::new();
    let joined = crate::connection::answered(&mut wire, "JOIN x", &mut |held| {
        heard.push((held.message.clone(), held.progress));
    })
    .unwrap();
    side.join().unwrap();
    assert_eq!(joined, (romevi_session::PlayerId::new(9), token.to_owned()));
    assert_eq!(
        heard,
        [
            ("Checking your account...".to_owned(), None),
            ("Position 2 of 4".to_owned(), Some(0.5)),
        ]
    );

    let (ours, theirs) = memory::pipe();
    let side = std::thread::spawn(move || {
        let mut wire = Wire::over(theirs).unwrap();
        wire.read().unwrap();
        wire.write("HELD 0 Waiting").unwrap();
        wire.write("ERROR refused Not on the whitelist").unwrap();
    });
    let mut wire = Wire::over(ours).unwrap();
    let refused = crate::connection::answered(&mut wire, "JOIN x", &mut |_| {});
    side.join().unwrap();
    assert!(matches!(refused, Err(Error::Refused(text)) if text == "Not on the whitelist"));
}
