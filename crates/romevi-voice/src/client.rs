// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The voice channel: a stream of the game's own connection to the server, attached to its seat
//! without taking another (`VOICEJOIN <version>`, answered `VOICEJOINED <id>`; the seat is the
//! connection's).
use crate::{
    VoiceError,
    packet::{Packet, Received, parse_reply},
};
use std::io::{BufRead, BufReader, Read, Write};

/// A byte stream both ways a voice channel runs over (a stream of the game's connection).
pub trait Channel: Read + Write + Send {}
impl<S: Read + Write + Send> Channel for S {}

/// A voice channel over a byte stream that already reaches the server.
pub struct Client<S = Box<dyn Channel>> {
    socket: BufReader<S>,
    pub player: u64,
}

/// A protocol version: 1 to 8 digits.
fn check(version: &str) -> Result<(), VoiceError> {
    if version.is_empty() || version.len() > 8 || !version.bytes().all(|c| c.is_ascii_digit()) {
        return Err(VoiceError::Protocol);
    }
    Ok(())
}

impl<S: Read + Write> Client<S> {
    /// Attach over `stream`, a new stream of the game's connection, speaking session protocol
    /// `version`. How long a read or a write may wait is the stream's own.
    pub fn attach_over(stream: S, version: &str) -> Result<Self, VoiceError> {
        check(version)?;
        let mut client = Self {
            socket: BufReader::new(stream),
            player: 0,
        };
        client.write(&format!("VOICEJOIN {version}"))?;
        let reply = client.read()?;
        let mut fields = reply.split_whitespace();
        match fields.next() {
            Some("VOICEJOINED") => {}
            Some("ERROR") => {
                return Err(match fields.next() {
                    Some("version" | "frame") => VoiceError::Protocol,
                    _ => VoiceError::Authentication,
                });
            }
            _ => return Err(VoiceError::Protocol),
        }
        client.player = fields
            .next()
            .ok_or(VoiceError::Frame)?
            .parse()
            .map_err(|_| VoiceError::Frame)?;
        if client.player == 0 || fields.next().is_some() {
            return Err(VoiceError::Frame);
        }
        Ok(client)
    }

    pub fn exchange(&mut self, packet: Option<&Packet>) -> Result<Vec<Received>, VoiceError> {
        self.write(&packet.map_or_else(|| "VOICES".into(), Packet::request))?;
        parse_reply(&self.read()?)
    }

    fn write(&mut self, frame: &str) -> Result<(), VoiceError> {
        if frame.len() > 8192 || frame.bytes().any(|b| matches!(b, b'\r' | b'\n')) {
            return Err(VoiceError::Frame);
        }
        self.socket.get_mut().write_all(frame.as_bytes())?;
        self.socket.get_mut().write_all(b"\n")?;
        Ok(())
    }

    fn read(&mut self) -> Result<String, VoiceError> {
        let mut bytes = Vec::new();
        self.socket
            .by_ref()
            .take(8194)
            .read_until(b'\n', &mut bytes)?;
        if bytes.len() > 8193 || bytes.last() != Some(&b'\n') {
            return Err(VoiceError::Frame);
        }
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
        if !bytes.is_ascii() {
            return Err(VoiceError::Frame);
        }
        String::from_utf8(bytes).map_err(|_| VoiceError::Frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{PipeReader, PipeWriter};

    /// One end of an in-memory stream both ways.
    struct End(PipeReader, PipeWriter);
    impl Read for End {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(buf)
        }
    }
    impl Write for End {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.1.write(buf)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.1.flush()
        }
    }
    fn stream() -> (End, End) {
        let (a_read, a_write) = std::io::pipe().unwrap();
        let (b_read, b_write) = std::io::pipe().unwrap();
        (End(a_read, b_write), End(b_read, a_write))
    }

    #[test]
    fn position_gap_does_not_close_the_voice_channel() {
        let (ours, theirs) = stream();
        let server = std::thread::spawn(move || {
            let mut socket = BufReader::new(theirs);
            for (expected, reply) in [
                ("VOICEJOIN 17", "VOICEJOINED 1\n"),
                ("VOICES", "ERROR voice-position\n"),
                ("VOICES", "VOICES 0\n"),
            ] {
                let mut line = String::new();
                socket.read_line(&mut line).unwrap();
                assert_eq!(line.trim_end(), expected);
                socket.get_mut().write_all(reply.as_bytes()).unwrap();
            }
        });
        let mut client = Client::attach_over(ours, "17").unwrap();
        assert_eq!(client.player, 1);
        assert!(matches!(client.exchange(None), Err(VoiceError::Position)));
        assert!(client.exchange(None).unwrap().is_empty());
        server.join().unwrap();
    }

    #[test]
    fn a_refusal_says_why() {
        let (ours, theirs) = stream();
        let server = std::thread::spawn(move || {
            let mut socket = BufReader::new(theirs);
            let mut line = String::new();
            socket.read_line(&mut line).unwrap();
            socket.get_mut().write_all(b"ERROR key\n").unwrap();
        });
        assert!(matches!(
            Client::attach_over(ours, "17"),
            Err(VoiceError::Authentication)
        ));
        server.join().unwrap();
        assert!(matches!(
            Client::attach_over(stream().0, "x"),
            Err(VoiceError::Protocol)
        ));
    }
}
