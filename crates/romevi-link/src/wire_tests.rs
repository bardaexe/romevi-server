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
