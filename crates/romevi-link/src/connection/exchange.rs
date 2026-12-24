// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The control stream of a seated game: one request, then its answer, always in step.
//!
//! The server answers in order and names no request in an answer. An answer that comes after its
//! wait ([`romevi_session::FRAME_TIMEOUT`]) would so be read as the next request's, and every one after it would
//! be off by one. The exchange therefore remembers that an answer is still to come, and reads and
//! drops it before it sends anything more. A server that lets [`GIVE_UP_AFTER`] waits pass, or a
//! stream that ended or can no longer be read as frames, is given up: nothing more is asked, and
//! the connection counts as lost ([`Exchange::lost`]).

use romevi_session::{Duplex, Error, FRAME_LIMIT, ROSTER_LIMIT, VERSION, Wire};
use std::io::{self, ErrorKind};

/// The waits for one answer after which the server counts as gone: the request's own, and one
/// more before the next request.
const GIVE_UP_AFTER: u32 = 2;

/// A control stream and whether an answer is still to come on it.
pub(crate) struct Exchange<S> {
    wire: Wire<S>,
    /// The waits that ended without the answer to the last request; 0 once it was read.
    waits: u32,
    /// The stream ended, or what follows on it is not a frame.
    broken: bool,
}

impl<S: Duplex> Exchange<S> {
    /// The exchange on `wire`, whose requests so far were all answered.
    pub(crate) fn over(wire: Wire<S>) -> Self {
        Self {
            wire,
            waits: 0,
            broken: false,
        }
    }

    /// The exchange on a new `wire`, which asks for the seat of `token` first, and the answer.
    pub(crate) fn resuming(wire: Wire<S>, token: &str) -> Result<(Self, String), Error> {
        let mut exchange = Self::over(wire);
        let answer = exchange.ask(&format!("RESUME {VERSION} {token}"))?;
        Ok((exchange, answer))
    }

    /// Whether the server was given up on this stream.
    pub(crate) fn lost(&self) -> bool {
        self.broken || self.waits >= GIVE_UP_AFTER
    }

    /// What a request on a stream given up fails with.
    pub(crate) fn given_up() -> Error {
        io::Error::new(ErrorKind::TimedOut, "the server stopped answering").into()
    }

    /// Send `request` and read its answer.
    pub(crate) fn ask(&mut self, request: &str) -> Result<String, Error> {
        self.ask_within(request, FRAME_LIMIT)
    }

    /// [`Exchange::ask`], for an answer of up to `limit` bytes.
    pub(crate) fn ask_within(&mut self, request: &str, limit: usize) -> Result<String, Error> {
        self.catch_up()?;
        let sent = self.wire.write(request);
        self.sent(sent)?;
        self.read(limit)
    }

    /// Send `request` with the raw `bytes` it announces, and read its answer.
    pub(crate) fn ask_with_bytes(&mut self, request: &str, bytes: &[u8]) -> Result<String, Error> {
        self.catch_up()?;
        let sent = self.wire.write_with_bytes(request, bytes);
        self.sent(sent)?;
        self.read(FRAME_LIMIT)
    }

    /// The answer that is still to come, read and dropped, before anything more is asked. What is
    /// left of one that came in part counts as it: it ends at the same newline.
    fn catch_up(&mut self) -> Result<(), Error> {
        if self.lost() {
            return Err(Self::given_up());
        }
        if self.waits > 0 {
            self.read(ROSTER_LIMIT)?;
        }
        Ok(())
    }

    /// A request refused here was not sent at all (`BadFrame`); any other failure may have cut it
    /// short.
    fn sent(&mut self, sent: Result<(), Error>) -> Result<(), Error> {
        if sent
            .as_ref()
            .is_err_and(|error| !matches!(error, Error::BadFrame))
        {
            self.broken = true;
        }
        sent
    }

    fn read(&mut self, limit: usize) -> Result<String, Error> {
        let answer = self.wire.read_within(limit);
        match &answer {
            Ok(_) => self.waits = 0,
            Err(error) if timed_out(error) => self.waits += 1,
            Err(_) => self.broken = true,
        }
        answer
    }
}

fn timed_out(error: &Error) -> bool {
    matches!(error, Error::Io(error)
        if matches!(error.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::io::{Read, Write};
    use std::time::Duration;

    /// A server played from a list: each read gives the next piece, or waits its time in vain
    /// (none). At the list's end the stream has ended.
    struct Played {
        reads: VecDeque<Option<&'static str>>,
        written: std::sync::Arc<std::sync::Mutex<String>>,
    }

    impl Read for Played {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            match self.reads.pop_front() {
                Some(Some(piece)) => {
                    buffer[..piece.len()].copy_from_slice(piece.as_bytes());
                    Ok(piece.len())
                }
                Some(None) => Err(ErrorKind::TimedOut.into()),
                None => Ok(0),
            }
        }
    }

    impl Write for Played {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let text = std::str::from_utf8(bytes).unwrap();
            self.written.lock().unwrap().push_str(text);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Duplex for Played {
        fn set_read_timeout(&mut self, _: Option<Duration>) -> io::Result<()> {
            Ok(())
        }
        fn set_write_timeout(&mut self, _: Option<Duration>) -> io::Result<()> {
            Ok(())
        }
    }

    /// The exchange with a server that plays `reads`, and what the game wrote to it.
    fn played(
        reads: &[Option<&'static str>],
    ) -> (Exchange<Played>, std::sync::Arc<std::sync::Mutex<String>>) {
        let written = std::sync::Arc::default();
        let stream = Played {
            reads: reads.iter().copied().collect(),
            written: std::sync::Arc::clone(&written),
        };
        (Exchange::over(Wire::over(stream).unwrap()), written)
    }

    #[test]
    fn a_late_answer_is_never_the_next_requests() {
        let (mut control, written) = played(&[
            None,
            Some("RESOURCES 0 0 x\n"),
            Some("OK\n"),
            Some("STATE\n"),
        ]);
        assert!(matches!(control.ask("RESOURCES 0"), Err(error) if timed_out(&error)));
        assert!(!control.lost());
        assert_eq!(control.ask_with_bytes("PUSH 2", b"{}").unwrap(), "OK");
        assert_eq!(control.ask_within("POLL", ROSTER_LIMIT).unwrap(), "STATE");
        assert_eq!(*written.lock().unwrap(), "RESOURCES 0\nPUSH 2\n{}POLL\n");
    }

    #[test]
    fn an_answer_cut_by_the_wait_is_dropped_to_its_end() {
        let (mut control, _) = played(&[Some("STATE free-"), None, Some("roam 1\nOK\n")]);
        assert!(control.ask("POLL").is_err());
        assert_eq!(control.ask("LOADED 0 free-roam").unwrap(), "OK");
    }

    #[test]
    fn a_server_that_answers_nothing_is_given_up_and_asked_nothing_more() {
        let (mut control, written) = played(&[None, None, Some("OK\n")]);
        assert!(control.ask("POLL").is_err());
        assert!(control.ask("RESOURCES 0").is_err());
        assert!(control.lost());
        assert!(control.ask("RESOURCES 0").is_err());
        // Only the first request went: the others waited for its answer.
        assert_eq!(*written.lock().unwrap(), "POLL\n");
    }

    #[test]
    fn a_stream_that_ended_is_given_up_at_once() {
        let (mut control, _) = played(&[Some("OK\n")]);
        assert_eq!(control.ask("POLL").unwrap(), "OK");
        assert!(control.ask("POLL").is_err());
        assert!(control.lost());
    }

    #[test]
    fn a_request_refused_here_and_an_error_of_the_server_leave_it_in_step() {
        let (mut control, written) = played(&[Some("ERROR rate\n"), Some("OK\n")]);
        assert!(matches!(control.ask("two\nlines"), Err(Error::BadFrame)));
        assert_eq!(control.ask("POLL").unwrap(), "ERROR rate");
        assert_eq!(control.ask("POLL").unwrap(), "OK");
        assert!(!control.lost());
        assert_eq!(*written.lock().unwrap(), "POLL\nPOLL\n");
    }
}
