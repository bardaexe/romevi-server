// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The frames both ends speak, over any byte stream: newline-terminated ASCII lines of at most
//! [`FRAME_LIMIT`] bytes, some followed by raw bytes (at most [`MAX_DATA`]). A [`Wire`] runs over
//! anything that is a [`Duplex`]: a QUIC stream (`romevi_link::Stream`), an in-memory pipe in
//! tests (`romevi_link::memory`).
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    time::{Duration, Instant},
};

use crate::{Error, FRAME_LIMIT, FRAME_TIMEOUT, MAX_DATA, parse_field};

/// A byte stream both ways whose reads and writes can be given a time limit: what a [`Wire`]
/// runs over.
pub trait Duplex: Read + Write {
    /// How long one read may wait for bytes; `None` waits without limit. A read that waited
    /// that long fails with `TimedOut` or `WouldBlock`.
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()>;
    /// How long one write may wait; `None` waits without limit.
    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()>;
    /// Where this stream's bytes go among the others of its connection: higher first (0 by
    /// default). A stream with no others (an in-memory pipe) has nothing to do.
    fn set_priority(&mut self, _priority: i32) {}
}

impl<D: Duplex + ?Sized> Duplex for Box<D> {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        (**self).set_read_timeout(timeout)
    }
    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        (**self).set_write_timeout(timeout)
    }
    fn set_priority(&mut self, priority: i32) {
        (**self).set_priority(priority);
    }
}

/// Text frames over a stream, the same on the game's side and the server's: ASCII lines ended
/// by a newline, at most [`FRAME_LIMIT`] bytes each, some followed by raw bytes. Reading a frame,
/// reading the bytes after a `DATA` head and writing each have [`FRAME_TIMEOUT`]; only
/// [`Wire::read_next`] may wait without end, for a request or push that has not come yet.
pub struct Wire<S>(BufReader<S>);

impl<S: Duplex> Wire<S> {
    /// Frames over `stream`.
    pub fn over(mut stream: S) -> io::Result<Self> {
        stream.set_write_timeout(Some(FRAME_TIMEOUT))?;
        Ok(Self(BufReader::new(stream)))
    }

    /// The stream itself, to look at.
    pub fn stream(&self) -> &S {
        self.0.get_ref()
    }

    /// The stream itself, to hand on. Bytes already read ahead and not yet returned are lost,
    /// so the stream is no longer fit for frames.
    pub fn into_inner(self) -> S {
        self.0.into_inner()
    }

    /// Where this stream's bytes go among the others of its connection ([`Duplex::set_priority`]).
    pub fn set_priority(&mut self, priority: i32) {
        self.0.get_mut().set_priority(priority);
    }

    /// The next frame, however long it takes to start: what a side that waits for the other's
    /// next request or push reads with (whether the other side is still there is the
    /// transport's to say). Once its first byte is in, the rest has `FRAME_TIMEOUT`.
    pub fn read_next(&mut self) -> Result<String, Error> {
        if self.0.buffer().is_empty() {
            self.0.get_mut().set_read_timeout(None)?;
            if self.0.fill_buf()?.is_empty() {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
            }
        }
        self.read()
    }

    /// Whether bytes of the next frame are here, without waiting for them.
    pub fn has_more(&mut self) -> Result<bool, Error> {
        if !self.0.buffer().is_empty() {
            return Ok(true);
        }
        self.0.get_mut().set_read_timeout(Some(Duration::ZERO))?;
        match self.0.fill_buf() {
            Ok([]) => Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
            Ok(_) => Ok(true),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                Ok(false)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// The next frame, which must arrive whole within `FRAME_TIMEOUT`: an answer.
    pub fn read(&mut self) -> Result<String, Error> {
        self.read_within(FRAME_LIMIT)
    }

    /// [`Wire::read`] of a frame that may be up to `limit` bytes: only the roster
    /// ([`ROSTER_LIMIT`](crate::ROSTER_LIMIT)) is longer than [`FRAME_LIMIT`].
    pub fn read_within(&mut self, limit: usize) -> Result<String, Error> {
        let deadline = Instant::now() + FRAME_TIMEOUT;
        let mut frame = Vec::new();
        loop {
            if self.0.buffer().is_empty() {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(io::Error::from(io::ErrorKind::TimedOut).into());
                }
                let left = left.max(Duration::from_millis(1));
                self.0.get_mut().set_read_timeout(Some(left))?;
            }
            let available = self.0.fill_buf()?;
            if available.is_empty() {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
            }
            let end = available.iter().position(|&byte| byte == b'\n');
            let taken = end.unwrap_or(available.len());
            frame.extend_from_slice(&available[..taken]);
            self.0.consume(taken + usize::from(end.is_some()));
            // Refused as soon as it shows, without waiting for the rest.
            if frame.len() > limit || !frame.is_ascii() {
                return Err(Error::BadFrame);
            }
            if end.is_some() {
                return String::from_utf8(frame).map_err(|_| Error::BadFrame);
            }
        }
    }

    /// Write one frame and its newline. One that is too long, not ASCII or holds a newline is
    /// refused, and nothing is written.
    pub fn write(&mut self, frame: &str) -> Result<(), Error> {
        self.write_within(frame, FRAME_LIMIT)
    }

    /// [`Wire::write`] of a frame that may be up to `limit` bytes: the roster
    /// ([`ROSTER_LIMIT`](crate::ROSTER_LIMIT)).
    pub fn write_within(&mut self, frame: &str, limit: usize) -> Result<(), Error> {
        if frame.len() > limit || !frame.is_ascii() || frame.contains('\n') {
            return Err(Error::BadFrame);
        }
        let mut line = Vec::with_capacity(frame.len() + 1);
        line.extend_from_slice(frame.as_bytes());
        line.push(b'\n');
        self.0.get_mut().write_all(&line)?;
        Ok(())
    }

    /// Read the `length` raw bytes that follow a `DATA` or `PUSH` frame.
    pub fn read_bytes(&mut self, length: usize) -> Result<Vec<u8>, Error> {
        if length > MAX_DATA {
            return Err(Error::BadFrame);
        }
        self.0.get_mut().set_read_timeout(Some(FRAME_TIMEOUT))?;
        let mut bytes = vec![0; length];
        self.0.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    /// Write `frame` and the raw bytes it announces.
    pub fn write_with_bytes(&mut self, frame: &str, bytes: &[u8]) -> Result<(), Error> {
        if bytes.len() > MAX_DATA {
            return Err(Error::BadFrame);
        }
        self.write(frame)?;
        self.0.get_mut().write_all(bytes)?;
        Ok(())
    }

    /// Read `DATA <length>` and its bytes (or the `ERROR` sent instead).
    pub fn read_data(&mut self) -> Result<Vec<u8>, Error> {
        let frame = self.read()?;
        let mut fields = frame.split_whitespace();
        match fields.next() {
            Some("DATA") => {
                let length = parse_field(fields.next())?;
                if fields.next().is_some() {
                    return Err(Error::BadFrame);
                }
                self.read_bytes(length)
            }
            Some("ERROR") => Err(fields.next().map_or(Error::BadFrame, Error::from_code)),
            _ => Err(Error::BadFrame),
        }
    }
}
