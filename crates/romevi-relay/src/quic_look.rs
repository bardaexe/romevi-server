// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether a new flow's first packet looks like QUIC version 1 (RFC 9000 and 9001), so junk
//! makes no flow. Only the first byte, the version and the size are read: the rest is sealed.

/// The long-header bit of the first byte.
const LONG_HEADER: u8 = 0x80;
/// The fixed bit, set in every QUIC version 1 packet.
const FIXED_BIT: u8 = 0x40;
/// The long header's packet type bits.
const LONG_TYPE: u8 = 0x30;
/// The type of an Initial packet.
const INITIAL: u8 = 0x00;
/// QUIC version 1.
const VERSION_1: u32 = 1;
/// The bytes of the first byte and the version.
const VERSION_END: usize = 5;
/// A client's Initial is padded to at least this (RFC 9000, section 14.1).
pub const MIN_INITIAL: usize = 1200;
/// The shortest short-header packet: the first byte, a packet number and the sample header
/// protection takes (4 bytes past the packet number's start, then 16), with no connection id.
const MIN_SHORT: usize = 21;

/// Whether `packet` may start a flow: a long-header Initial of version 1 at least
/// [`MIN_INITIAL`] bytes long (a player joining), or a short-header packet (a player whose
/// router gave it a new port mid-session).
pub fn may_start_flow(packet: &[u8]) -> bool {
    let Some(&first) = packet.first() else {
        return false;
    };
    if first & FIXED_BIT == 0 {
        return false;
    }
    if first & LONG_HEADER == 0 {
        return packet.len() >= MIN_SHORT;
    }
    let Some(version) = packet.get(1..VERSION_END) else {
        return false;
    };
    let version = u32::from_be_bytes(version.try_into().expect("four bytes"));
    version == VERSION_1 && first & LONG_TYPE == INITIAL && packet.len() >= MIN_INITIAL
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn junk_starts_no_flow() {
        assert!(!may_start_flow(&[]));
        assert!(!may_start_flow(&[0x00; 1300]));
        assert!(!may_start_flow(&[0x06; 1300]), "a tunnel frame");
        assert!(!may_start_flow(&[0x01, 0x00, 0x00, 0x00]), "STUN");
        // A long header of another version, or too short, or not an Initial.
        let mut initial = vec![0u8; MIN_INITIAL];
        initial[0] = LONG_HEADER | FIXED_BIT | INITIAL;
        initial[1..VERSION_END].copy_from_slice(&VERSION_1.to_be_bytes());
        assert!(may_start_flow(&initial));
        assert!(!may_start_flow(&initial[..MIN_INITIAL - 1]));
        let mut other = initial.clone();
        other[1..VERSION_END].copy_from_slice(&2u32.to_be_bytes());
        assert!(!may_start_flow(&other));
        let mut handshake = initial.clone();
        handshake[0] = LONG_HEADER | FIXED_BIT | 0x20;
        assert!(!may_start_flow(&handshake));
        assert!(!may_start_flow(&initial[..3]));
        assert!(may_start_flow(&[FIXED_BIT; MIN_SHORT]));
        assert!(!may_start_flow(&[FIXED_BIT; MIN_SHORT - 1]));
    }
}
