// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Screen recordings as fragmented MP4 (ISO/IEC 14496-12, the base media file format; H.264 in
//! it by ISO/IEC 14496-15): the game writes them ([`Writer`]) and the server checks every part
//! before it keeps it ([`part_facts`]).
//!
//! A recording is one video track. Its first part is `ftyp` and `moov` (the track, with the
//! encoder's parameter sets), then each part is one or more fragments, a `moof` and its `mdat`.
//! Every part is whole boxes, so what the server has written is a file that plays at every part,
//! however the recording ends. A fragment never holds more than [`crate::record::PART_MAX`]
//! bytes, and one starts at every key frame.

mod avc;
mod fragment;
mod movie;
mod read;
mod writer;

pub use avc::ParameterSets;
pub use read::{Facts, fragment_end, head, part_facts};
pub use writer::{Sample, TooLarge, Writer};

/// The bytes of a box's head: its size and its type, four bytes each.
pub const HEAD: usize = 8;
/// The track every recording's picture is (the only one).
const TRACK: u32 = 1;

/// The types of the boxes written and read here.
mod kinds {
    pub const FTYP: [u8; 4] = *b"ftyp";
    pub const MOOV: [u8; 4] = *b"moov";
    pub const MOOF: [u8; 4] = *b"moof";
    pub const MDAT: [u8; 4] = *b"mdat";
    pub const TRAF: [u8; 4] = *b"traf";
    pub const TFDT: [u8; 4] = *b"tfdt";
    pub const TRUN: [u8; 4] = *b"trun";
}

/// A box of `kind` around `body`.
fn plain(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(HEAD + body.len());
    let size = u32::try_from(HEAD + body.len()).unwrap_or(u32::MAX);
    bytes.extend_from_slice(&size.to_be_bytes());
    bytes.extend_from_slice(&kind);
    bytes.extend_from_slice(body);
    bytes
}

/// A full box (a version and 24 bits of flags first) of `kind` around `body`.
fn full(kind: [u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let mut inner = Vec::with_capacity(4 + body.len());
    inner.push(version);
    inner.extend_from_slice(&flags.to_be_bytes()[1..]);
    inner.extend_from_slice(body);
    plain(kind, &inner)
}

/// Big-endian numbers one after another, as boxes write them.
#[derive(Default)]
struct Body(Vec<u8>);

impl Body {
    fn u16(mut self, value: u16) -> Self {
        self.0.extend_from_slice(&value.to_be_bytes());
        self
    }
    fn u32(mut self, value: u32) -> Self {
        self.0.extend_from_slice(&value.to_be_bytes());
        self
    }
    fn u64(mut self, value: u64) -> Self {
        self.0.extend_from_slice(&value.to_be_bytes());
        self
    }
    fn bytes(mut self, value: &[u8]) -> Self {
        self.0.extend_from_slice(value);
        self
    }
    fn zeros(mut self, count: usize) -> Self {
        self.0.resize(self.0.len() + count, 0);
        self
    }
}

#[cfg(test)]
mod tests;
