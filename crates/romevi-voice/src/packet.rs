// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Voice packets: one 40 ms Opus frame and its sequence number, as a datagram of the `VOICE`
//! lane carries it (`romevi_session::datagram::voice`).
pub use romevi_session::datagram::voice::Heard;

use crate::{MAX_PACKET, VoiceError};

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

    pub fn sequence(&self) -> u32 {
        self.sequence
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// A packet as a listener receives it: who spoke it, how it is heard and how loud, as the
/// server says.
#[derive(Clone, Debug, PartialEq)]
pub struct Received {
    pub speaker: u64,
    pub heard: Heard,
    /// How loud this listener hears this speaker, in percent, as a resource on the server set
    /// it.
    pub volume: u8,
    /// The id of the effect this listener hears it through (`romevi_session::voice_effect`), or
    /// `NO_EFFECT`.
    pub effect: u8,
    /// The speaker lets the server record their voice.
    pub recordable: bool,
    pub packet: Packet,
}

/// Whether `next` comes after `last` in 32-bit serial-number order: it is 1 to 2^31 − 1
/// steps ahead, counting through the wrap from 4294967295 to 0.
pub fn is_newer(last: u32, next: u32) -> bool {
    let ahead = next.wrapping_sub(last);
    ahead != 0 && ahead < SERIAL_HALF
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
        let packet = Packet::new(u32::MAX, vec![0; MAX_PACKET]).unwrap();
        assert_eq!(
            (packet.sequence(), packet.bytes().len()),
            (u32::MAX, MAX_PACKET)
        );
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
