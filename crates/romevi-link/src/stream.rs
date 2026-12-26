// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A QUIC stream as a [`Duplex`]: what a [`romevi_session::Wire`] runs over on a real connection. A read
//! that waited its time fails with `TimedOut`; one whose connection ended with a known reason
//! fails with the session's kind for it ([`crate::error::transport`]).
use crate::error::transport;
use romevi_session::Duplex;
use std::{
    io::{self, Read, Write},
    time::Duration,
};

/// A QUIC stream of a game's or a server's connection.
pub struct Stream(romevi_quic::Stream);

impl From<romevi_quic::Stream> for Stream {
    fn from(stream: romevi_quic::Stream) -> Self {
        Self(stream)
    }
}

impl From<Stream> for romevi_quic::Stream {
    fn from(stream: Stream) -> Self {
        stream.0
    }
}

impl Read for Stream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        Read::read(&mut self.0, buffer).map_err(transport)
    }
}

impl Write for Stream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Write::write(&mut self.0, bytes).map_err(transport)
    }
    fn flush(&mut self) -> io::Result<()> {
        Write::flush(&mut self.0).map_err(transport)
    }
}

impl Duplex for Stream {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        romevi_quic::Stream::set_read_timeout(&self.0, timeout);
        Ok(())
    }
    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        romevi_quic::Stream::set_write_timeout(&self.0, timeout);
        Ok(())
    }
    fn set_priority(&mut self, priority: i32) {
        romevi_quic::Stream::set_priority(&self.0, priority);
    }
}
