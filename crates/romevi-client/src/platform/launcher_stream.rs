// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The connection the launcher's lines run on (`super::launcher`): its named pipe on Windows, its
//! Unix socket elsewhere, and a loopback address (`tcp:127.0.0.1:<port>`) for a game inside Wine or
//! Proton, which cannot reach a Unix socket of the launcher outside. The lines are authenticated
//! the same on all three: any program of this PC can connect, and none can say anything.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use super::launcher::Error;

/// What a loopback endpoint starts with.
const TCP: &str = "tcp:";
const TCP_CONNECT: Duration = Duration::from_secs(5);
/// How long a reply may take on a socket: past the launcher's own minute.
const READ_TIMEOUT: Duration = Duration::from_secs(65);
/// Tries at opening the launcher's pipe while every instance is busy, and the wait between.
#[cfg(windows)]
const CONNECT_TRIES: usize = 20;
#[cfg(windows)]
const BUSY_WAIT: Duration = Duration::from_millis(50);
/// `ERROR_PIPE_BUSY`: every instance of the pipe is taken.
#[cfg(windows)]
const ERROR_PIPE_BUSY: i32 = 231;

#[cfg(windows)]
type Local = std::fs::File;
#[cfg(not(windows))]
type Local = std::os::unix::net::UnixStream;

pub(super) enum Stream {
    Local(Local),
    Tcp(TcpStream),
}

impl Read for Stream {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Stream::Local(local) => local.read(buffer),
            Stream::Tcp(socket) => socket.read(buffer),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        match self {
            Stream::Local(local) => local.write(bytes),
            Stream::Tcp(socket) => socket.write(bytes),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Stream::Local(local) => local.flush(),
            Stream::Tcp(socket) => socket.flush(),
        }
    }
}

/// The address of a loopback endpoint; none for any other, one on the network included.
pub(super) fn loopback(endpoint: &str) -> Option<SocketAddr> {
    let address: SocketAddr = endpoint.strip_prefix(TCP)?.parse().ok()?;
    (address.ip().is_loopback() && address.port() != 0).then_some(address)
}

pub(super) fn connect(endpoint: &str) -> Result<Stream, Error> {
    let Some(address) = loopback(endpoint) else {
        return local(endpoint).map(Stream::Local);
    };
    let socket = TcpStream::connect_timeout(&address, TCP_CONNECT)?;
    socket.set_read_timeout(Some(READ_TIMEOUT))?;
    socket.set_nodelay(true)?;
    Ok(Stream::Tcp(socket))
}

#[cfg(windows)]
fn local(endpoint: &str) -> Result<Local, Error> {
    // A named pipe opens like a file; the launcher answers each line within its 5 s timeout.
    for _ in 0..CONNECT_TRIES {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(endpoint)
        {
            Ok(file) => return Ok(file),
            // All instances busy: wait a moment, as WaitNamedPipe would.
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                std::thread::sleep(BUSY_WAIT)
            }
            Err(error) => return Err(error.into()),
        }
    }
    Err(Error::Missing)
}

#[cfg(not(windows))]
fn local(endpoint: &str) -> Result<Local, Error> {
    let stream = Local::connect(endpoint)?;
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_loopback_address_with_a_port_is_one() {
        assert!(loopback("tcp:127.0.0.1:4000").is_some());
        assert!(loopback("tcp:[::1]:4000").is_some());
        for endpoint in [
            "tcp:192.0.2.7:4000",
            "tcp:127.0.0.1:0",
            "tcp:localhost:4000",
            "tcp:127.0.0.1",
            "127.0.0.1:4000",
            r"\\.\pipe\romevi-1",
        ] {
            assert_eq!(loopback(endpoint), None, "{endpoint}");
        }
    }

    #[test]
    fn a_line_goes_there_and_back_over_loopback() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("{TCP}{}", listener.local_addr().unwrap());
        let launcher = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut line = [0u8; 5];
            socket.read_exact(&mut line).unwrap();
            socket.write_all(&line).unwrap();
        });
        let mut stream = connect(&endpoint).unwrap();
        stream.write_all(b"PING\n").unwrap();
        let mut back = [0u8; 5];
        stream.read_exact(&mut back).unwrap();
        assert_eq!(&back, b"PING\n");
        launcher.join().unwrap();
    }
}
