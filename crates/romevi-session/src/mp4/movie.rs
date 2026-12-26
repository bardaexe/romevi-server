// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A recording's first part: `ftyp` and `moov`, one video track whose samples all come in
//! fragments (ISO/IEC 14496-12, 8.2 to 8.8). Its sample entry is H.264's (`avc1` with its `avcC`,
//! ISO/IEC 14496-15, 5.4) or Motion JPEG's (`jpeg`, the same visual sample entry with no child
//! box: each sample is a whole JPEG picture that says everything about itself).

use super::{Body, TRACK, full, kinds, plain};
use crate::screen::TIMESCALE;

/// The brands the file says it follows: the base format with fragments (`iso6`), and H.264 in
/// it when it is ([`AVC_BRAND`]).
const MAJOR_BRAND: [u8; 4] = *b"isom";
const MINOR_VERSION: u32 = 0x200;
const COMPATIBLE: [[u8; 4]; 3] = [*b"isom", *b"iso6", *b"mp41"];
/// The brand of a file with H.264 in it, after the base format's two.
const AVC_BRAND: [u8; 4] = *b"avc1";
/// Where [`AVC_BRAND`] goes among the compatible brands.
const AVC_BRAND_AT: usize = 2;
/// The movie's own timescale: its header says no length (fragments do), so any will do.
const MOVIE_TIMESCALE: u32 = 1000;
/// 1.0 as 16.16 fixed point (the movie's rate), and as 8.8 (its volume).
const ONE_16_16: u32 = 0x0001_0000;
const ONE_8_8: u16 = 0x0100;
/// The unity transformation matrix every header carries (ISO/IEC 14496-12, 8.2.2.3).
const UNITY_MATRIX: [u32; 9] = [ONE_16_16, 0, 0, 0, ONE_16_16, 0, 0, 0, 0x4000_0000];
/// A track that is shown and part of the movie (`tkhd`'s flags).
const TRACK_ENABLED_IN_MOVIE: u32 = 0x3;
/// The language "und" (undetermined), packed in three five-bit letters.
const UNDETERMINED: u16 = 0x55C4;
/// A `vmhd`'s flags are always 1; a `url ` with flag 1 means "in this file".
const ALWAYS_ONE: u32 = 1;
/// 72 dots an inch, 16.16 fixed point: a sample entry's resolution.
const DPI_72: u32 = 0x0048_0000;
/// A sample entry's depth: colour, no alpha.
const COLOUR_DEPTH: u16 = 0x0018;
/// The bytes of a sample entry's compressor name.
const COMPRESSOR_NAME: usize = 32;
/// "No colour table" in a sample entry.
const NO_COLOUR_TABLE: u16 = 0xFFFF;
/// The handler's name, ended by a zero.
const HANDLER_NAME: &[u8] = b"Video\0";

/// The sample entry of a recording's track.
#[derive(Clone, Copy, Debug)]
pub(super) enum Entry<'a> {
    /// H.264, with the `avcC` body (the encoder's parameter sets).
    Avc(&'a [u8]),
    /// Motion JPEG.
    Jpeg,
}

/// `ftyp` and `moov` for a `width` by `height` picture with the sample entry `entry`.
pub(super) fn header(width: u16, height: u16, entry: Entry<'_>) -> Vec<u8> {
    let mut compatible = COMPATIBLE.to_vec();
    if let Entry::Avc(_) = entry {
        compatible.insert(AVC_BRAND_AT, AVC_BRAND);
    }
    let mut brands = Body::default().bytes(&MAJOR_BRAND).u32(MINOR_VERSION);
    for brand in compatible {
        brands = brands.bytes(&brand);
    }
    let mut bytes = plain(kinds::FTYP, &brands.0);
    let movie = [mvhd(), trak(width, height, entry), mvex()].concat();
    bytes.extend_from_slice(&plain(kinds::MOOV, &movie));
    bytes
}

fn matrix(body: Body) -> Body {
    UNITY_MATRIX
        .iter()
        .fold(body, |body, value| body.u32(*value))
}

fn mvhd() -> Vec<u8> {
    let body = Body::default()
        .u32(0) // created
        .u32(0) // modified
        .u32(MOVIE_TIMESCALE)
        .u32(0) // length: in the fragments
        .u32(ONE_16_16)
        .u16(ONE_8_8)
        .zeros(10);
    let body = matrix(body).zeros(24).u32(TRACK + 1);
    full(*b"mvhd", 0, 0, &body.0)
}

fn trak(width: u16, height: u16, entry: Entry<'_>) -> Vec<u8> {
    let body = Body::default()
        .u32(0) // created
        .u32(0) // modified
        .u32(TRACK)
        .zeros(4)
        .u32(0) // length
        .zeros(8)
        .u16(0) // layer
        .u16(0) // alternate group
        .u16(0) // volume: a picture has none
        .zeros(2);
    let body = matrix(body)
        .u32(u32::from(width) << 16)
        .u32(u32::from(height) << 16);
    let tkhd = full(*b"tkhd", 0, TRACK_ENABLED_IN_MOVIE, &body.0);
    plain(kinds::TRAK, &[tkhd, mdia(width, height, entry)].concat())
}

fn mdia(width: u16, height: u16, entry: Entry<'_>) -> Vec<u8> {
    let mdhd = Body::default()
        .u32(0)
        .u32(0)
        .u32(TIMESCALE)
        .u32(0)
        .u16(UNDETERMINED)
        .u16(0);
    let hdlr = Body::default()
        .u32(0)
        .bytes(b"vide")
        .zeros(12)
        .bytes(HANDLER_NAME);
    let vmhd = Body::default().u16(0).zeros(6);
    let url = full(*b"url ", 0, ALWAYS_ONE, &[]);
    let dref = full(*b"dref", 0, 0, &Body::default().u32(1).bytes(&url).0);
    let dinf = plain(*b"dinf", &dref);
    let minf = [
        full(*b"vmhd", 0, ALWAYS_ONE, &vmhd.0),
        dinf,
        stbl(width, height, entry),
    ]
    .concat();
    let parts = [
        full(*b"mdhd", 0, 0, &mdhd.0),
        full(*b"hdlr", 0, 0, &hdlr.0),
        plain(kinds::MINF, &minf),
    ];
    plain(kinds::MDIA, &parts.concat())
}

/// The sample table: the sample entry, and no samples (they are in the fragments).
fn stbl(width: u16, height: u16, entry: Entry<'_>) -> Vec<u8> {
    let visual = Body::default()
        .zeros(6)
        .u16(1) // data reference
        .zeros(16)
        .u16(width)
        .u16(height)
        .u32(DPI_72)
        .u32(DPI_72)
        .u32(0)
        .u16(1) // frames a sample
        .zeros(COMPRESSOR_NAME)
        .u16(COLOUR_DEPTH)
        .u16(NO_COLOUR_TABLE);
    let sample_entry = match entry {
        Entry::Avc(configuration) => plain(
            kinds::AVC1,
            &visual.bytes(&plain(*b"avcC", configuration)).0,
        ),
        Entry::Jpeg => plain(kinds::JPEG, &visual.0),
    };
    let stsd = full(
        kinds::STSD,
        0,
        0,
        &Body::default().u32(1).bytes(&sample_entry).0,
    );
    let none = Body::default().u32(0).0;
    let stsz = Body::default().u32(0).u32(0).0;
    let parts = [
        stsd,
        full(*b"stts", 0, 0, &none),
        full(*b"stsc", 0, 0, &none),
        full(*b"stsz", 0, 0, &stsz),
        full(*b"stco", 0, 0, &none),
    ];
    plain(kinds::STBL, &parts.concat())
}

/// That the samples are in fragments, with no defaults (each fragment says its own).
fn mvex() -> Vec<u8> {
    let trex = Body::default().u32(TRACK).u32(1).u32(0).u32(0).u32(0);
    plain(*b"mvex", &full(*b"trex", 0, 0, &trex.0))
}
