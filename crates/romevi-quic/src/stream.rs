// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A bidirectional stream as a blocking handle, like a `TcpStream`.

use std::{
    fmt, io,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use quinn_proto::{FinishError, ReadError, ReadableError, StreamId, VarInt, WriteError};

use crate::connection::Connection;

/// One bidirectional stream. Methods take `&self`, so one thread may read while another writes.
/// Dropping it finishes the sending side (a clean end, like closing a socket) and stops the
/// receiving side if it was not read to the end.
pub struct Stream {
    connection: Connection,
    id: StreamId,
    timeouts: Mutex<(Option<Duration>, Option<Duration>)>,
    finished: AtomicBool,
    ended: AtomicBool,
}

impl fmt::Debug for Stream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stream").field("id", &self.id).finish()
    }
}

fn deadline_after(timeout: Option<Duration>) -> Option<Instant> {
    timeout.map(|timeout| Instant::now() + timeout)
}

impl Stream {
    pub(crate) fn new(connection: Connection, id: StreamId) -> Self {
        Self {
            connection,
            id,
            timeouts: Mutex::new((None, None)),
            finished: AtomicBool::new(false),
            ended: AtomicBool::new(false),
        }
    }

    /// The stream's number in its connection.
    pub fn id(&self) -> u64 {
        self.id.into()
    }

    /// The connection the stream belongs to.
    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    /// Reads what has arrived, waiting for at least one byte. `Ok(0)` is the end of the stream.
    pub fn read(&self, buf: &mut [u8], deadline: Option<Instant>) -> io::Result<usize> {
        if buf.is_empty() || self.ended.load(Ordering::Acquire) {
            return Ok(0);
        }
        let id = self.id;
        let read =
            self.connection
                .endpoint()
                .wait(self.connection.slot(), deadline, |state, slot| {
                    let entry = state.entry(slot)?;
                    let mut stream = entry.conn.recv_stream(id);
                    let mut chunks = match stream.read(true) {
                        Ok(chunks) => chunks,
                        // Read to the end and freed already.
                        Err(ReadableError::ClosedStream) => return Ok(Some(0)),
                        Err(error) => return Err(io::Error::other(error)),
                    };
                    let mut filled = 0;
                    let mut end = false;
                    let mut failure = None;
                    while filled < buf.len() {
                        match chunks.next(buf.len() - filled) {
                            Ok(Some(chunk)) => {
                                buf[filled..filled + chunk.bytes.len()]
                                    .copy_from_slice(&chunk.bytes);
                                filled += chunk.bytes.len();
                            }
                            Ok(None) => {
                                end = true;
                                break;
                            }
                            Err(ReadError::Blocked) => break,
                            Err(ReadError::Reset(code)) => {
                                failure = Some(stream_error("reset by the peer", code));
                                break;
                            }
                        }
                    }
                    if chunks.finalize().should_transmit() {
                        state.touch(slot.handle);
                    }
                    if filled > 0 {
                        Ok(Some(filled))
                    } else if end {
                        Ok(Some(0))
                    } else if let Some(failure) = failure {
                        Err(failure)
                    } else {
                        Ok(None)
                    }
                })?;
        if read == 0 {
            self.ended.store(true, Ordering::Release);
        }
        Ok(read)
    }

    /// Writes some of `data`, waiting while flow control allows nothing.
    pub fn write(&self, data: &[u8], deadline: Option<Instant>) -> io::Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        let id = self.id;
        self.connection
            .endpoint()
            .wait(self.connection.slot(), deadline, |state, slot| {
                if let Some(reason) = slot.closed.get() {
                    return Err(reason.clone().into());
                }
                let entry = state.entry(slot)?;
                match entry.conn.send_stream(id).write(data) {
                    Ok(written) => {
                        state.touch(slot.handle);
                        Ok(Some(written))
                    }
                    Err(WriteError::Blocked) => Ok(None),
                    Err(WriteError::Stopped(code)) => {
                        Err(stream_error("stopped by the peer", code))
                    }
                    Err(WriteError::ClosedStream) => Err(io::Error::new(
                        io::ErrorKind::BrokenPipe,
                        "the stream is finished",
                    )),
                }
            })
    }

    /// Writes all of `data` before the deadline.
    pub fn write_all(&self, mut data: &[u8], deadline: Option<Instant>) -> io::Result<()> {
        while !data.is_empty() {
            let written = self.write(data, deadline)?;
            data = &data[written..];
        }
        Ok(())
    }

    /// Ends the sending side cleanly: the peer reads to the end, then `Ok(0)`.
    pub fn finish(&self) -> io::Result<()> {
        if self.finished.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let id = self.id;
        self.connection
            .endpoint()
            .wait(self.connection.slot(), None, |state, slot| {
                let entry = state.entry(slot)?;
                match entry.conn.send_stream(id).finish() {
                    Ok(()) => {
                        state.touch(slot.handle);
                        Ok(Some(()))
                    }
                    Err(FinishError::Stopped(code)) => {
                        Err(stream_error("stopped by the peer", code))
                    }
                    Err(FinishError::ClosedStream) => Ok(Some(())),
                }
            })
    }

    /// After [`Stream::finish`]: waits until the peer acknowledged everything written (or
    /// stopped the stream). Use it before closing the connection when the last answer matters.
    pub fn wait_finished(&self, deadline: Option<Instant>) -> io::Result<()> {
        let id = self.id;
        self.connection
            .endpoint()
            .wait(self.connection.slot(), deadline, |state, slot| {
                let entry = state.entry(slot)?;
                Ok(entry.acknowledged.remove(&id).then_some(()))
            })
    }

    /// Abandons the sending side with a code; unsent data is discarded.
    pub fn reset(&self, code: u32) {
        self.finished.store(true, Ordering::Release);
        let id = self.id;
        let _ = self
            .connection
            .endpoint()
            .wait(self.connection.slot(), None, |state, slot| {
                let entry = state.entry(slot)?;
                let _ = entry.conn.send_stream(id).reset(VarInt::from_u32(code));
                state.touch(slot.handle);
                Ok(Some(()))
            });
    }

    /// Asks the peer to stop sending, with a code; what arrives later is discarded.
    pub fn stop(&self, code: u32) {
        self.ended.store(true, Ordering::Release);
        let id = self.id;
        let _ = self
            .connection
            .endpoint()
            .wait(self.connection.slot(), None, |state, slot| {
                let entry = state.entry(slot)?;
                let _ = entry.conn.recv_stream(id).stop(VarInt::from_u32(code));
                state.touch(slot.handle);
                Ok(Some(()))
            });
        // A read of this stream waiting on another thread ends now (it reads the end).
        self.connection.slot().ready.notify_all();
    }

    /// Send priority among this connection's streams: higher goes first (default 0).
    pub fn set_priority(&self, priority: i32) {
        let id = self.id;
        let _ = self
            .connection
            .endpoint()
            .wait(self.connection.slot(), None, |state, slot| {
                let _ = state
                    .entry(slot)?
                    .conn
                    .send_stream(id)
                    .set_priority(priority);
                Ok(Some(()))
            });
    }

    /// The limit of each `io::Read` call (`None`: wait for ever). Like `TcpStream`'s.
    pub fn set_read_timeout(&self, timeout: Option<Duration>) {
        self.lock_timeouts().0 = timeout;
    }

    /// The limit of each `io::Write` call (`None`: wait for ever).
    pub fn set_write_timeout(&self, timeout: Option<Duration>) {
        self.lock_timeouts().1 = timeout;
    }

    fn lock_timeouts(&self) -> std::sync::MutexGuard<'_, (Option<Duration>, Option<Duration>)> {
        self.timeouts
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }
}

fn stream_error(what: &str, code: VarInt) -> io::Error {
    io::Error::new(
        io::ErrorKind::ConnectionReset,
        format!("stream {what} (code {code})"),
    )
}

impl io::Read for &Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let deadline = deadline_after(self.lock_timeouts().0);
        Stream::read(self, buf, deadline)
    }
}

impl io::Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        io::Read::read(&mut &*self, buf)
    }
}

impl io::Write for &Stream {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let deadline = deadline_after(self.lock_timeouts().1);
        Stream::write(self, data, deadline)
    }

    /// Written data leaves as soon as congestion control allows; nothing to flush.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl io::Write for Stream {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        io::Write::write(&mut &*self, data)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let finish = !self.finished.load(Ordering::Acquire);
        let stop = !self.ended.load(Ordering::Acquire);
        if !finish && !stop {
            return;
        }
        let id = self.id;
        let _ = self
            .connection
            .endpoint()
            .wait(self.connection.slot(), None, |state, slot| {
                if slot.closed.get().is_some() {
                    return Ok(Some(()));
                }
                let entry = state.entry(slot)?;
                if finish {
                    let _ = entry.conn.send_stream(id).finish();
                }
                if stop {
                    let _ = entry.conn.recv_stream(id).stop(VarInt::from_u32(0));
                }
                state.touch(slot.handle);
                Ok(Some(()))
            });
    }
}
