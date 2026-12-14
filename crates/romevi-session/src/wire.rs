//! The frames both ends speak, over any byte stream: newline-terminated ASCII lines of at most
//! [`FRAME_LIMIT`] bytes, some followed by raw bytes (at most [`MAX_DATA`]). A [`Wire`] runs over
//! anything that is a [`Duplex`]: a TCP connection today, an in-memory pipe in tests
//! ([`crate::memory`]).
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpStream,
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
}

impl Duplex for TcpStream {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        TcpStream::set_read_timeout(self, timeout)
    }
    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        TcpStream::set_write_timeout(self, timeout)
    }
}

impl<D: Duplex + ?Sized> Duplex for Box<D> {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        (**self).set_read_timeout(timeout)
    }
    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        (**self).set_write_timeout(timeout)
    }
}

/// One byte stream carrying newline-terminated ASCII frames of at most `FRAME_LIMIT` bytes,
/// used by both ends. A whole frame, the raw bytes after one, and every write each have
/// `FRAME_TIMEOUT`.
pub struct Wire<S = TcpStream>(BufReader<S>);

impl Wire<TcpStream> {
    /// A TCP connection: frames go out at once (no Nagle delay).
    pub fn new(socket: TcpStream) -> io::Result<Self> {
        socket.set_nodelay(true)?;
        Self::over(socket)
    }
}

impl<S: Duplex> Wire<S> {
    /// Frames over `stream`.
    pub fn over(mut stream: S) -> io::Result<Self> {
        stream.set_write_timeout(Some(FRAME_TIMEOUT))?;
        Ok(Self(BufReader::new(stream)))
    }

    /// Hand off a one-shot connection after reading its initial request line.
    /// Buffered input is discarded; callers must not resume the session protocol.
    pub fn into_inner(self) -> S {
        self.0.into_inner()
    }

    pub fn read(&mut self) -> Result<String, Error> {
        let start = Instant::now();
        let mut frame = Vec::new();
        loop {
            let time_left = FRAME_TIMEOUT
                .checked_sub(start.elapsed())
                .filter(|time| !time.is_zero())
                .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))?;
            self.0
                .get_mut()
                .set_read_timeout(Some(time_left.max(Duration::from_millis(1))))?;
            let input = self.0.fill_buf()?;
            if input.is_empty() {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
            }
            let end = input.iter().position(|&b| b == b'\n');
            let chunk = end.map_or(input, |i| &input[..i]);
            if chunk.len() > FRAME_LIMIT.saturating_sub(frame.len()) || !chunk.is_ascii() {
                return Err(Error::BadFrame);
            }
            frame.extend_from_slice(chunk);
            let consumed = chunk.len() + usize::from(end.is_some());
            self.0.consume(consumed);
            if end.is_some() {
                return String::from_utf8(frame).map_err(|_| Error::BadFrame);
            }
        }
    }

    pub fn write(&mut self, frame: &str) -> Result<(), Error> {
        if frame.len() > FRAME_LIMIT || !frame.is_ascii() || frame.contains('\n') {
            return Err(Error::BadFrame);
        }
        let stream = self.0.get_mut();
        stream.write_all(frame.as_bytes())?;
        stream.write_all(b"\n")?;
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
            Some("ERROR") => return Err(Error::from_code(fields.next().ok_or(Error::BadFrame)?)),
            Some("DATA") => {}
            _ => return Err(Error::BadFrame),
        }
        let length: usize = parse_field(fields.next())?;
        if fields.next().is_some() {
            return Err(Error::BadFrame);
        }
        self.read_bytes(length)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory;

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
}
