// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! An in-memory byte stream both ways ([`pipe`]): a [`Duplex`] with no network under it, so the
//! frames and the handlers above them can be run without a socket (tests use it).
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

use romevi_session::Duplex;

/// The bytes going one way, and whether either end hung up.
#[derive(Default)]
struct Flow {
    bytes: VecDeque<u8>,
    closed: bool,
}

#[derive(Default)]
struct Channel {
    flow: Mutex<Flow>,
    ready: Condvar,
}

impl Channel {
    fn close(&self) {
        self.flow.lock().unwrap_or_else(|e| e.into_inner()).closed = true;
        self.ready.notify_all();
    }
}

/// One end of a [`pipe`]. What one end writes the other reads, in order. Writes never wait;
/// reads wait at most their timeout. Dropping an end (or calling its [`Pipe::closer`]) ends
/// the stream both ways: the other end reads the end of the stream, and its writes fail.
pub struct Pipe {
    incoming: Arc<Channel>,
    outgoing: Arc<Channel>,
    read_timeout: Option<Duration>,
}

/// Two ends of one in-memory stream.
pub fn pipe() -> (Pipe, Pipe) {
    let (one, two) = (Arc::<Channel>::default(), Arc::<Channel>::default());
    (
        Pipe {
            incoming: Arc::clone(&one),
            outgoing: Arc::clone(&two),
            read_timeout: None,
        },
        Pipe {
            incoming: two,
            outgoing: one,
            read_timeout: None,
        },
    )
}

impl Pipe {
    /// Something that ends this stream from anywhere, as shutting a socket down does: what
    /// waits to read at either end reads the end of the stream.
    pub fn closer(&self) -> impl FnOnce() + Send + 'static {
        let (incoming, outgoing) = (Arc::clone(&self.incoming), Arc::clone(&self.outgoing));
        move || {
            incoming.close();
            outgoing.close();
        }
    }
}

impl Read for Pipe {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let deadline = self.read_timeout.map(|timeout| Instant::now() + timeout);
        let mut flow = self.incoming.flow.lock().unwrap_or_else(|e| e.into_inner());
        while flow.bytes.is_empty() && !flow.closed {
            flow = match deadline {
                None => self
                    .incoming
                    .ready
                    .wait(flow)
                    .unwrap_or_else(|e| e.into_inner()),
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    self.incoming
                        .ready
                        .wait_timeout(flow, left)
                        .unwrap_or_else(|e| e.into_inner())
                        .0
                }
            };
        }
        let count = buffer.len().min(flow.bytes.len());
        for (slot, byte) in buffer.iter_mut().zip(flow.bytes.drain(..count)) {
            *slot = byte;
        }
        Ok(count)
    }
}

impl Write for Pipe {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut flow = self.outgoing.flow.lock().unwrap_or_else(|e| e.into_inner());
        if flow.closed {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        flow.bytes.extend(bytes);
        drop(flow);
        self.outgoing.ready.notify_all();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Duplex for Pipe {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        if timeout.is_some_and(|timeout| timeout.is_zero()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.read_timeout = timeout;
        Ok(())
    }
    /// Writes never wait.
    fn set_write_timeout(&mut self, _: Option<Duration>) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        self.incoming.close();
        self.outgoing.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_cross_in_order_and_a_hang_up_ends_the_stream() {
        let (mut one, mut two) = pipe();
        one.write_all(b"hello ").unwrap();
        one.write_all(b"world").unwrap();
        let mut read = [0; 32];
        let count = two.read(&mut read).unwrap();
        assert_eq!(&read[..count], b"hello world");
        two.set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        assert_eq!(
            two.read(&mut read).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        one.write_all(b"last").unwrap();
        drop(one);
        // What was written before the hang up is still read, then the end.
        let count = two.read(&mut read).unwrap();
        assert_eq!(&read[..count], b"last");
        assert_eq!(two.read(&mut read).unwrap(), 0);
        assert_eq!(
            two.write(b"x").unwrap_err().kind(),
            io::ErrorKind::BrokenPipe
        );
    }

    #[test]
    fn a_closer_wakes_a_waiting_reader() {
        let (one, mut two) = pipe();
        let close = two.closer();
        let reader = std::thread::spawn(move || {
            let mut read = [0; 8];
            two.read(&mut read).unwrap()
        });
        std::thread::sleep(Duration::from_millis(20));
        close();
        assert_eq!(reader.join().unwrap(), 0);
        drop(one);
    }
}
