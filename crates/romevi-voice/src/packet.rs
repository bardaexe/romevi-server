// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Strict, bounded Opus wire values. Speaker identity exists only in server replies.
use crate::{MAX_PACKET, VoiceError};
use base64::{Engine as _, engine::general_purpose::STANDARD};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    sequence: u32,
    bytes: Vec<u8>,
}

impl Packet {
    pub fn new(sequence: u32, bytes: Vec<u8>) -> Result<Self, VoiceError> {
        if bytes.is_empty() || bytes.len() > MAX_PACKET {
            return Err(VoiceError::Frame);
        }
        Ok(Self { sequence, bytes })
    }
    pub const fn sequence(&self) -> u32 {
        self.sequence
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn parse(sequence: &str, data: &str) -> Result<Self, VoiceError> {
        if data.len() > MAX_PACKET.div_ceil(3) * 4 {
            return Err(VoiceError::Frame);
        }
        Self::new(
            sequence.parse().map_err(|_| VoiceError::Frame)?,
            STANDARD.decode(data).map_err(|_| VoiceError::Frame)?,
        )
    }
    pub fn encoded(&self) -> String {
        STANDARD.encode(&self.bytes)
    }
    pub fn request(&self) -> String {
        format!("VOICE {} {}", self.sequence, self.encoded())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Received {
    pub speaker: u64,
    pub packet: Packet,
}

pub fn parse_reply(frame: &str) -> Result<Vec<Received>, VoiceError> {
    if frame.len() > 8192 {
        return Err(VoiceError::Frame);
    }
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("VOICES") => {}
        Some("ERROR") if fields.next() == Some("voice-position") && fields.next().is_none() => {
            return Err(VoiceError::Position);
        }
        _ => return Err(VoiceError::Protocol),
    }
    let count = fields
        .next()
        .ok_or(VoiceError::Frame)?
        .parse::<usize>()
        .map_err(|_| VoiceError::Frame)?;
    if count > 4 {
        return Err(VoiceError::Frame);
    }
    let mut packets = Vec::with_capacity(count);
    for token in fields {
        let mut parts = token.split(':');
        let speaker = parts
            .next()
            .ok_or(VoiceError::Frame)?
            .parse::<u64>()
            .map_err(|_| VoiceError::Frame)?;
        let sequence = parts.next().ok_or(VoiceError::Frame)?;
        let data = parts.next().ok_or(VoiceError::Frame)?;
        if speaker == 0 || parts.next().is_some() || packets.len() >= count {
            return Err(VoiceError::Frame);
        }
        packets.push(Received {
            speaker,
            packet: Packet::parse(sequence, data)?,
        });
    }
    if packets.len() != count {
        return Err(VoiceError::Frame);
    }
    Ok(packets)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_oversized_and_malformed_packets() {
        assert!(Packet::new(1, vec![0; MAX_PACKET + 1]).is_err());
        assert!(Packet::parse("1", "!!").is_err());
        assert!(parse_reply("VOICES 1 4:3:AQ== extra").is_err());
        assert!(parse_reply("VOICES 1 0:3:AQ==").is_err());
    }
    #[test]
    fn roundtrip_preserves_binary_audio() {
        let packet = Packet::new(u32::MAX, vec![0, 255, 1, 7]).unwrap();
        let reply = format!("VOICES 1 7:{}:{}", packet.sequence(), packet.encoded());
        assert_eq!(
            parse_reply(&reply).unwrap(),
            vec![Received { speaker: 7, packet }]
        );
    }
}
