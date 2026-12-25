// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Opening the capture stream on a game's connection ([`romevi_session::record`]): the parts of
//! the player's recordings, sent after every other stream.

use crate::{Stream, error::transport};
use romevi_session::record::{Capture, PRIORITY};
use romevi_session::{CONNECT_TIMEOUT, Error, Wire};
use std::time::Instant;

/// What opens a capture stream on a game's connection, from any thread
/// ([`crate::Connection::capture_link`]). It keeps the connection open while it is kept.
#[derive(Clone)]
pub struct CaptureLink(pub(crate) romevi_quic::Connection);

impl CaptureLink {
    /// A new stream on the connection for the seat's recordings (`CAPTURE`).
    pub fn open(&self) -> Result<Capture<Stream>, Error> {
        let stream = self
            .0
            .open_bi(Some(Instant::now() + CONNECT_TIMEOUT))
            .map_err(transport)?;
        stream.set_priority(PRIORITY);
        Capture::over(Wire::over(Stream::from(stream))?)
    }
}

#[cfg(test)]
mod tests {
    use crate::memory;
    use romevi_session::record::{Capture, parse_part};
    use romevi_session::{Error, VERSION, Wire};

    #[test]
    fn a_capture_stream_sends_parts_after_its_hello() {
        let (ours, theirs) = memory::pipe();
        let side = std::thread::spawn(move || {
            let mut wire = Wire::over(theirs).unwrap();
            assert_eq!(wire.read().unwrap(), format!("CAPTURE {VERSION}"));
            wire.write("CAPTURE").unwrap();
            let (id, length) = parse_part(&wire.read().unwrap()).unwrap();
            assert_eq!(
                (id, wire.read_bytes(length).unwrap()),
                (9, b"OggS".to_vec())
            );
        });
        let mut capture = Capture::over(Wire::over(ours).unwrap()).unwrap();
        capture.part(9, b"OggS").unwrap();
        assert!(matches!(capture.part(9, &[]), Err(Error::BadFrame)));
        side.join().unwrap();
    }

    #[test]
    fn a_refused_capture_stream_says_why() {
        let (ours, theirs) = memory::pipe();
        let side = std::thread::spawn(move || {
            let mut wire = Wire::over(theirs).unwrap();
            wire.read().unwrap();
            wire.write("ERROR version").unwrap();
        });
        assert!(matches!(
            Capture::over(Wire::over(ours).unwrap()),
            Err(Error::Version)
        ));
        side.join().unwrap();
    }
}
