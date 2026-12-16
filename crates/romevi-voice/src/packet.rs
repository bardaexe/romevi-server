// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Voice packets and the lines that carry them.
//!
//! A packet is one 40 ms Opus frame and its sequence number. On the wire it is
//! `<sequence> <base64>` in a request (`VOICE 15 AQID`) and `<speaker>:<sequence>:<base64>` in a
//! reply (`VOICES 2 7:15:AQID 9:301:BAUG`).
use base64::{Engine, engine::general_purpose::STANDARD};

use crate::{MAX_PACKET, VoiceError};

/// The longest line either side reads or writes, without its newline.
pub const MAX_LINE: usize = 8192;
/// The most packets one reply carries.
pub const MAX_PER_REPLY: usize = 4;
/// The longest base64 text of one packet (the base64 of [`MAX_PACKET`] bytes).
pub const MAX_ENCODED: usize = MAX_PACKET.div_ceil(3) * 4;

/// Half the 32-bit serial-number space: a sequence at least this far ahead counts as behind.
const SERIAL_HALF: u32 = 1 << 31;

/// One encoded frame and its sequence number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    sequence: u32,
    bytes: Vec<u8>,
}

impl Packet {
    /// A packet of 1 to [`MAX_PACKET`] bytes.
    pub fn new(sequence: u32, bytes: Vec<u8>) -> Result<Self, VoiceError> {
        if bytes.is_empty() || bytes.len() > MAX_PACKET {
            return Err(VoiceError::Frame);
        }
        Ok(Self { sequence, bytes })
    }

    /// A packet from its wire text: a decimal sequence and the base64 of its bytes.
    pub fn parse(sequence: &str, data: &str) -> Result<Self, VoiceError> {
        // Refused before decoding, so an oversized field costs nothing.
        if data.len() > MAX_ENCODED {
            return Err(VoiceError::Frame);
        }
        let sequence = decimal(sequence)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or(VoiceError::Frame)?;
        let bytes = STANDARD.decode(data).map_err(|_| VoiceError::Frame)?;
        Self::new(sequence, bytes)
    }

    pub fn sequence(&self) -> u32 {
        self.sequence
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The bytes as standard base64.
    pub fn encoded(&self) -> String {
        STANDARD.encode(&self.bytes)
    }

    /// The request that sends it: `VOICE <sequence> <base64>`.
    pub fn request(&self) -> String {
        format!("VOICE {} {}", self.sequence, self.encoded())
    }
}

/// A packet as a listener receives it: who spoke it, as the server says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Received {
    pub speaker: u64,
    pub packet: Packet,
}

/// Whether `next` comes after `last` in 32-bit serial-number order: it is 1 to 2^31 − 1
/// steps ahead, counting through the wrap from 4294967295 to 0.
pub fn is_newer(last: u32, next: u32) -> bool {
    let ahead = next.wrapping_sub(last);
    ahead != 0 && ahead < SERIAL_HALF
}

/// The reply that hands `entries` (at most [`MAX_PER_REPLY`]) to a listener:
/// `VOICES <n>` and an entry ` <speaker>:<sequence>:<base64>` for each.
pub fn reply(entries: &[Received]) -> String {
    let mut line = format!("VOICES {}", entries.len());
    for entry in entries {
        line.push_str(&format!(
            " {}:{}:{}",
            entry.speaker,
            entry.packet.sequence,
            entry.packet.encoded()
        ));
    }
    line
}

/// A reply line, read: the packets it hands over, oldest first.
///
/// `ERROR voice-position` is [`VoiceError::Position`] (the channel stays usable); any other
/// word than `VOICES` is [`VoiceError::Protocol`]; anything malformed is [`VoiceError::Frame`].
pub fn parse_reply(line: &str) -> Result<Vec<Received>, VoiceError> {
    if line.len() > MAX_LINE {
        return Err(VoiceError::Frame);
    }
    if line == "ERROR voice-position" {
        return Err(VoiceError::Position);
    }
    let mut fields = line.split_ascii_whitespace();
    if fields.next() != Some("VOICES") {
        return Err(VoiceError::Protocol);
    }
    let count = fields
        .next()
        .and_then(decimal)
        .filter(|&n| n <= MAX_PER_REPLY as u64)
        .ok_or(VoiceError::Frame)?;
    let entries: Vec<&str> = fields.collect();
    if entries.len() as u64 != count {
        return Err(VoiceError::Frame);
    }
    entries.into_iter().map(entry).collect()
}

/// One ` <speaker>:<sequence>:<base64>` entry of a reply.
fn entry(text: &str) -> Result<Received, VoiceError> {
    let mut parts = text.split(':');
    let (Some(speaker), Some(sequence), Some(data), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(VoiceError::Frame);
    };
    let speaker = decimal(speaker)
        .filter(|&id| id != 0)
        .ok_or(VoiceError::Frame)?;
    Ok(Received {
        speaker,
        packet: Packet::parse(sequence, data)?,
    })
}

/// A plain decimal number (digits only: no sign, no spaces) that fits 64 bits.
pub(crate) fn decimal(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_keep_their_bounds() {
        assert!(matches!(
            Packet::new(1, vec![0; MAX_PACKET + 1]),
            Err(VoiceError::Frame)
        ));
        assert!(matches!(Packet::new(1, Vec::new()), Err(VoiceError::Frame)));
        assert!(Packet::new(1, vec![0; MAX_PACKET]).is_ok());

        assert!(matches!(Packet::parse("1", "AQ*D"), Err(VoiceError::Frame)));
        // Padding is part of standard base64.
        assert!(matches!(Packet::parse("1", "AQ"), Err(VoiceError::Frame)));
        let longest = STANDARD.encode(vec![7; MAX_PACKET]);
        assert_eq!(longest.len(), MAX_ENCODED);
        assert_eq!(MAX_ENCODED, 1700);
        assert!(Packet::parse("1", &longest).is_ok());
        let too_long = format!("{longest}AAAA");
        assert!(matches!(
            Packet::parse("1", &too_long),
            Err(VoiceError::Frame)
        ));

        for sequence in ["x", "", "-1", "+1", "4294967296", "1 "] {
            assert!(
                matches!(Packet::parse(sequence, "AQID"), Err(VoiceError::Frame)),
                "{sequence:?}"
            );
        }
        let packet = Packet::parse("4294967295", "AQID").unwrap();
        assert_eq!(
            (packet.sequence(), packet.bytes()),
            (u32::MAX, &[1, 2, 3][..])
        );
        assert_eq!(packet.request(), "VOICE 4294967295 AQID");
    }

    #[test]
    fn replies_are_read_strictly() {
        let frame = |line: &str| matches!(parse_reply(line), Err(VoiceError::Frame));
        assert!(frame("VOICES 1 7:1:AQID 8:2:AQID"));
        assert!(frame("VOICES 2 7:1:AQID"));
        assert!(frame("VOICES 1 0:1:AQID"));
        assert!(frame("VOICES 5"));
        assert!(frame("VOICES 1 7:1:AQID:9"));
        assert!(frame("VOICES 1 7:1"));
        assert!(frame("VOICES"));
        assert!(frame("VOICES x"));
        assert!(frame(&format!("VOICES 0 {}", " ".repeat(MAX_LINE))));
        assert!(matches!(
            parse_reply("ERROR voice"),
            Err(VoiceError::Protocol)
        ));
        assert!(matches!(
            parse_reply("ERROR key"),
            Err(VoiceError::Protocol)
        ));
        assert!(matches!(parse_reply("HELLO"), Err(VoiceError::Protocol)));
        assert!(matches!(
            parse_reply("ERROR voice-position"),
            Err(VoiceError::Position)
        ));
        assert!(parse_reply("VOICES 0").unwrap().is_empty());

        let sent = Received {
            speaker: 7,
            packet: Packet::new(u32::MAX, vec![0, 255, 1, 7]).unwrap(),
        };
        let line = reply(std::slice::from_ref(&sent));
        assert!(line.starts_with("VOICES 1 7:4294967295:"));
        assert_eq!(parse_reply(&line).unwrap(), vec![sent]);
    }

    #[test]
    fn newer_follows_serial_order() {
        assert!(is_newer(0, 1));
        assert!(is_newer(u32::MAX, 0));
        assert!(is_newer(5, 5 + (1 << 31) - 1));
        assert!(!is_newer(5, 5));
        assert!(!is_newer(5, 4));
        assert!(!is_newer(0, 1 << 31));
    }
}
