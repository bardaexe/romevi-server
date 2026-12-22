// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The control stream's lines (link version 1): what each says, written and read back.
//!
//! ```text
//! server → relay   LINK 1 <server_nonce: 64 hex>
//! relay  → server  RELAY 1 <relay_nonce: 64 hex> <players' port> <public host:port, or ->
//! server → relay   PROOF <64 hex>
//! relay  → server  LINKED   or   REFUSED <secret|version>
//! relay  → server  STATS <six counts>   every few seconds
//! ```
//!
//! A line is at most [`MAX_LINE`] bytes, newline included; anything else ends the link.

use super::{Stats, VERSION};
use crate::secret::NONCE_BYTES;
use romevi_quic::Stream;
use std::{io, time::Instant};

/// The longest line, its newline included.
pub const MAX_LINE: usize = 512;
/// The bytes of a proof (HMAC-SHA256).
pub const PROOF_BYTES: usize = 32;
/// What `RELAY` says when relay.cfg names no public address.
const NO_PUBLIC: &str = "-";

/// One line of the control stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// The server's first line: its link version and nonce.
    Link {
        version: u32,
        nonce: [u8; NONCE_BYTES],
    },
    /// The relay's answer: its version and nonce, the players' port, and the players' address
    /// relay.cfg names (`relay_public`), if any.
    Relay {
        version: u32,
        nonce: [u8; NONCE_BYTES],
        players_port: u16,
        public: Option<String>,
    },
    /// The server's proof that it holds the secret.
    Proof([u8; PROOF_BYTES]),
    /// The relay took the proof: the tunnel is open.
    Linked,
    /// The relay refused the link, and why.
    Refused(Refusal),
    /// What the relay counted so far.
    Stats(Stats),
}

/// Why a relay refused a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The proof was wrong: another secret.
    Secret,
    /// Another link version.
    Version,
}

impl Refusal {
    fn word(self) -> &'static str {
        match self {
            Refusal::Secret => "secret",
            Refusal::Version => "version",
        }
    }
}

impl Line {
    /// The line's text, its newline included.
    pub fn text(&self) -> String {
        let body = match self {
            Line::Link { version, nonce } => format!("LINK {version} {}", hex(nonce)),
            Line::Relay {
                version,
                nonce,
                players_port,
                public,
            } => format!(
                "RELAY {version} {} {players_port} {}",
                hex(nonce),
                public.as_deref().unwrap_or(NO_PUBLIC)
            ),
            Line::Proof(proof) => format!("PROOF {}", hex(proof)),
            Line::Linked => "LINKED".to_owned(),
            Line::Refused(why) => format!("REFUSED {}", why.word()),
            Line::Stats(stats) => format!("STATS {}", stats.text()),
        };
        body + "\n"
    }

    /// Reads one line's text (without its newline); `None` when it says nothing this version
    /// knows. A `LINK` or `RELAY` of another version is read (its version kept) so the other
    /// side can be told.
    pub fn parse(text: &str) -> Option<Line> {
        let mut words = text.split(' ');
        let line = match words.next()? {
            "LINK" => Line::Link {
                version: words.next()?.parse().ok()?,
                nonce: unhex(words.next()?)?,
            },
            "RELAY" => {
                let version = words.next()?.parse().ok()?;
                let nonce = unhex(words.next()?)?;
                let players_port = words.next()?.parse().ok()?;
                let public = match words.next()? {
                    NO_PUBLIC => None,
                    public => Some(public.to_owned()),
                };
                Line::Relay {
                    version,
                    nonce,
                    players_port,
                    public,
                }
            }
            "PROOF" => Line::Proof(unhex(words.next()?)?),
            "LINKED" => Line::Linked,
            "REFUSED" => Line::Refused(match words.next()? {
                "secret" => Refusal::Secret,
                "version" => Refusal::Version,
                _ => return None,
            }),
            "STATS" => Line::Stats(Stats::parse(&mut words)?),
            _ => return None,
        };
        words.next().is_none().then_some(line)
    }

    /// Whether a `LINK` or `RELAY` speaks this side's version.
    pub fn same_version(&self) -> bool {
        match self {
            Line::Link { version, .. } | Line::Relay { version, .. } => *version == VERSION,
            _ => true,
        }
    }
}

/// Lines read from a stream, with what arrived past the last one kept for the next.
pub struct Lines {
    stream: Stream,
    pending: Vec<u8>,
}

impl Lines {
    /// Reads lines from `stream`.
    pub fn new(stream: Stream) -> Self {
        Self {
            stream,
            pending: Vec::new(),
        }
    }

    /// The stream, to write on.
    pub fn stream(&self) -> &Stream {
        &self.stream
    }

    /// Writes one line.
    pub fn send(&self, line: &Line, deadline: Option<Instant>) -> io::Result<()> {
        self.stream.write_all(line.text().as_bytes(), deadline)
    }

    /// The next line, by `deadline`. A line too long, not UTF-8 or not understood, or the
    /// stream's end, is an error.
    pub fn next(&mut self, deadline: Option<Instant>) -> io::Result<Line> {
        let text = self.next_text(deadline)?;
        Line::parse(&text).ok_or_else(|| invalid("a line the link does not know"))
    }

    fn next_text(&mut self, deadline: Option<Instant>) -> io::Result<String> {
        loop {
            if let Some(end) = self.pending.iter().position(|&byte| byte == b'\n') {
                let line: Vec<u8> = self.pending.drain(..=end).collect();
                let text = String::from_utf8(line[..end].to_vec())
                    .map_err(|_| invalid("a line that is not text"))?;
                return Ok(text);
            }
            if self.pending.len() >= MAX_LINE {
                return Err(invalid("a line longer than 512 bytes"));
            }
            let mut buffer = [0u8; MAX_LINE];
            let room = MAX_LINE - self.pending.len();
            let read = self.stream.read(&mut buffer[..room], deadline)?;
            if read == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the link's stream ended",
                ));
            }
            self.pending.extend_from_slice(&buffer[..read]);
        }
    }
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
}

/// Lower-case hex.
pub(crate) fn hex(bytes: &[u8]) -> String {
    hex::encode(bytes)
}

/// Exactly `N` bytes from lower- or upper-case hex.
pub(crate) fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let mut bytes = [0u8; N];
    hex::decode_to_slice(text, &mut bytes).ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_reads_back() {
        let lines = [
            Line::Link {
                version: VERSION,
                nonce: [7; NONCE_BYTES],
            },
            Line::Relay {
                version: VERSION,
                nonce: [9; NONCE_BYTES],
                players_port: 46060,
                public: Some("play.example.com:46060".to_owned()),
            },
            Line::Relay {
                version: 2,
                nonce: [9; NONCE_BYTES],
                players_port: 46060,
                public: None,
            },
            Line::Proof([3; PROOF_BYTES]),
            Line::Linked,
            Line::Refused(Refusal::Secret),
            Line::Refused(Refusal::Version),
            Line::Stats(Stats {
                flows: 1,
                verified: 2,
                refused_new: 3,
                refused_rate: 4,
                bytes_to_server: 5,
                bytes_to_players: 6,
            }),
        ];
        for line in lines {
            let text = line.text();
            assert!(text.len() <= MAX_LINE);
            assert_eq!(Line::parse(text.trim_end_matches('\n')), Some(line));
        }
    }

    #[test]
    fn unknown_lines_are_none() {
        for text in [
            "",
            "HELLO",
            "LINK 1",
            "LINK 1 abc",
            "LINK x 0707070707070707070707070707070707070707070707070707070707070707",
            "LINKED now",
            "REFUSED maybe",
            "PROOF 00",
            "STATS 1 2 3",
        ] {
            assert_eq!(Line::parse(text), None, "{text}");
        }
        let other = Line::parse(
            &Line::Link {
                version: 2,
                nonce: [1; NONCE_BYTES],
            }
            .text()
            .replace('\n', ""),
        )
        .unwrap();
        assert!(!other.same_version());
    }
}
