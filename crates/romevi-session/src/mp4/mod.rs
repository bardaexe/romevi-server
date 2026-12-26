// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Screen recordings as fragmented MP4 (ISO/IEC 14496-12, the base media file format): the game
//! writes them ([`Writer`]) and the server checks every part before it keeps it ([`part_facts`],
//! [`codec`], [`jpeg_samples`]).
//!
//! A recording is a video track and, with sound, an audio track beside it (AAC, ISO/IEC 14496-14).
//! The picture is in one of two codecs ([`Codec`]): H.264 (by ISO/IEC 14496-15, sample entry
//! `avc1`) from Windows' own encoder, or, on a PC without a working one, Motion JPEG (each frame a
//! baseline JPEG picture, ITU-T T.81, sample entry `jpeg`) from the game's own.
//! Its first part is `ftyp` and `moov` (the tracks, each with its encoder's parameters), then each
//! part is one or more fragments, a `moof` and its `mdat`: a run of the picture's samples, the
//! sound's behind it, or one of them alone.
//! Every part is whole boxes, so what the server has written is a file that plays at every part,
//! however the recording ends. A fragment never holds more than [`crate::record::PART_MAX`]
//! bytes; in H.264 one starts at every key frame (in Motion JPEG every frame is one, so fragments
//! are cut by time and size only).

mod avc;
mod fragment;
mod jpeg;
mod movie;
mod read;
mod sound;
mod writer;

pub use avc::ParameterSets;
pub use jpeg::jpeg_samples;
pub use read::{Facts, codec, file_end, head, part_facts};
pub use sound::{AAC_LC_48000_STEREO, AacConfig};
pub use writer::{Sample, TooLarge, Writer};

/// The bytes of a box's head: its size and its type, four bytes each.
pub const HEAD: usize = 8;
/// The track every recording's picture is.
const PICTURE: u32 = 1;
/// The track its sound is, when it has one.
const SOUND: u32 = 2;

/// The video codec of a recording's track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Codec {
    /// H.264, from Windows' own encoder.
    H264,
    /// Motion JPEG: every frame a baseline JPEG picture, from the game's own encoder when the
    /// PC has no working H.264 one.
    Jpeg,
}

impl Codec {
    /// The word the script API and the log give for it.
    pub fn word(self) -> &'static str {
        match self {
            Codec::H264 => "h264",
            Codec::Jpeg => "mjpeg",
        }
    }

    /// The type of its track's sample entry (`stsd`'s first box).
    pub fn entry(self) -> [u8; 4] {
        match self {
            Codec::H264 => kinds::AVC1,
            Codec::Jpeg => kinds::JPEG,
        }
    }
}

/// The types of the boxes written and read here.
mod kinds {
    pub const FTYP: [u8; 4] = *b"ftyp";
    pub const MOOV: [u8; 4] = *b"moov";
    pub const MOOF: [u8; 4] = *b"moof";
    pub const MDAT: [u8; 4] = *b"mdat";
    pub const TRAF: [u8; 4] = *b"traf";
    pub const TFHD: [u8; 4] = *b"tfhd";
    pub const TFDT: [u8; 4] = *b"tfdt";
    pub const TRUN: [u8; 4] = *b"trun";
    pub const TRAK: [u8; 4] = *b"trak";
    pub const MDIA: [u8; 4] = *b"mdia";
    pub const MINF: [u8; 4] = *b"minf";
    pub const STBL: [u8; 4] = *b"stbl";
    pub const STSD: [u8; 4] = *b"stsd";
    /// The sample entries: H.264, and Motion JPEG (the type players map to JPEG pictures).
    pub const AVC1: [u8; 4] = *b"avc1";
    pub const JPEG: [u8; 4] = *b"jpeg";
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
mod sound_tests;
#[cfg(test)]
mod tests;
