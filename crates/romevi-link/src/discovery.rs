// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Asking a server what anyone may learn about it ([`romevi_session::discovery`]) on a new
//! connection.

use crate::error::{closed, transport};
use romevi_quic::Trust;
use romevi_session::discovery::TIMEOUT;
use romevi_session::{Error, FRAME_LIMIT};
use std::{io, net::SocketAddr, time::Instant};

/// The bytes one read of an answer takes.
const READ_BUFFER: usize = 2048;

/// Ask a server one question on a new connection and read its one-line answer, all within
/// [`TIMEOUT`]. The answer comes without its newline.
pub fn exchange(address: SocketAddr, trust: Trust, line: &str) -> Result<String, Error> {
    if line.len() > FRAME_LIMIT || !line.is_ascii() || line.contains(['\n', '\r']) {
        return Err(Error::BadFrame);
    }
    let deadline = Instant::now() + TIMEOUT;
    let mut config = romevi_quic::Config::game();
    config.connect_timeout = TIMEOUT;
    let endpoint = romevi_quic::Endpoint::client_for(address, config).map_err(transport)?;
    let quic = endpoint.connect(address, trust).map_err(closed)?;
    let stream = quic.open_bi(Some(deadline)).map_err(transport)?;
    stream
        .write_all(format!("{line}\n").as_bytes(), Some(deadline))
        .map_err(transport)?;
    let mut answer = Vec::new();
    let mut buffer = [0u8; READ_BUFFER];
    loop {
        let read = stream
            .read(&mut buffer, Some(deadline))
            .map_err(transport)?;
        if read == 0 {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
        }
        let chunk = &buffer[..read];
        let end = chunk.iter().position(|&byte| byte == b'\n');
        answer.extend_from_slice(&chunk[..end.unwrap_or(read)]);
        if answer.len() > FRAME_LIMIT || !answer.is_ascii() {
            return Err(Error::BadFrame);
        }
        if end.is_some() {
            break;
        }
    }
    String::from_utf8(answer).map_err(|_| Error::BadFrame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_is_not_one_line_is_refused_before_connecting() {
        // A line that is not one line is refused before anything is connected.
        let nowhere: SocketAddr = "127.0.0.1:9".parse().unwrap();
        for line in ["PUBLIC 1\r", "PUBLIC\n1", "PUBLIC ü"] {
            assert!(
                matches!(
                    exchange(nowhere, Trust::Loopback, line),
                    Err(Error::BadFrame)
                ),
                "{line:?}"
            );
        }
    }
}
