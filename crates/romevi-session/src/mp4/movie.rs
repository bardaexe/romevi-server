// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A recording's first part: `ftyp` and `moov`, a video track and the sound's beside it, if there is
//! one ([`super::sound`]), whose samples all come in fragments (ISO/IEC 14496-12, 8.2 to 8.8). The
//! picture's sample entry is H.264's (`avc1` with its `avcC`, ISO/IEC 14496-15, 5.4) or Motion
//! JPEG's (`jpeg`, the same visual sample entry with no child box: each sample is a whole JPEG
//! picture that says everything about itself).

use super::sound::{self, AacConfig};
use super::{Body, PICTURE, SOUND, full, kinds, plain};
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
pub(super) const ONE_8_8: u16 = 0x0100;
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
/// What the picture's numbers mean (`colr`, ISO/IEC 14496-12, 12.1.5; the values of ITU-T H.273):
/// the primaries and the transfer of BT.709, which screens use, and the matrix of BT.601 in the
/// limited range, which the game makes its NV12 with. Unsaid, a player guesses by the size.
const PRIMARIES_BT709: u16 = 1;
const TRANSFER_BT709: u16 = 1;
const MATRIX_BT601: u16 = 6;
const LIMITED_RANGE: u8 = 0;
/// The handler's name, ended by a zero.
const HANDLER_NAME: &[u8] = b"Video\0";

/// The sample entry of a recording's picture.
#[derive(Clone, Copy, Debug)]
pub(super) enum Entry<'a> {
    /// H.264, with the `avcC` body (the encoder's parameter sets).
    Avc(&'a [u8]),
    /// Motion JPEG.
    Jpeg,
}

/// `ftyp` and `moov` for a `width` by `height` picture with the sample entry `entry`, and for the
/// sound `sound` describes, if there is any.
pub(super) fn header(
    width: u16,
    height: u16,
    entry: Entry<'_>,
    sound: Option<AacConfig>,
) -> Vec<u8> {
    let mut compatible = COMPATIBLE.to_vec();
    if let Entry::Avc(_) = entry {
        compatible.insert(AVC_BRAND_AT, AVC_BRAND);
    }
    let mut brands = Body::default().bytes(&MAJOR_BRAND).u32(MINOR_VERSION);
    for brand in compatible {
        brands = brands.bytes(&brand);
    }
    let mut bytes = plain(kinds::FTYP, &brands.0);
    let last = if sound.is_some() { SOUND } else { PICTURE };
    let mut movie = [mvhd(last), trak(width, height, entry)].concat();
    if let Some(config) = sound {
        movie.extend_from_slice(&sound::trak(config));
    }
    movie.extend_from_slice(&mvex(last));
    bytes.extend_from_slice(&plain(kinds::MOOV, &movie));
    bytes
}

fn matrix(body: Body) -> Body {
    UNITY_MATRIX
        .iter()
        .fold(body, |body, value| body.u32(*value))
}

/// The movie's header, for tracks up to `last`.
fn mvhd(last: u32) -> Vec<u8> {
    let body = Body::default()
        .u32(0) // created
        .u32(0) // modified
        .u32(MOVIE_TIMESCALE)
        .u32(0) // length: in the fragments
        .u32(ONE_16_16)
        .u16(ONE_8_8)
        .zeros(10);
    let body = matrix(body).zeros(24).u32(last + 1);
    full(*b"mvhd", 0, 0, &body.0)
}

fn trak(width: u16, height: u16, entry: Entry<'_>) -> Vec<u8> {
    let vmhd = full(*b"vmhd", 0, ALWAYS_ONE, &[0; 8]);
    let entry = picture_entry(width, height, entry);
    let media = mdia(TIMESCALE, *b"vide", HANDLER_NAME, &vmhd, &entry);
    plain(
        kinds::TRAK,
        &[tkhd(PICTURE, 0, (width, height)), media].concat(),
    )
}

/// The head of track `track`, heard at `volume` (8.8 fixed point; a picture has none) and shown at
/// `size` pixels (a sound has none).
pub(super) fn tkhd(track: u32, volume: u16, (width, height): (u16, u16)) -> Vec<u8> {
    let body = Body::default()
        .u32(0) // created
        .u32(0) // modified
        .u32(track)
        .zeros(4)
        .u32(0) // length
        .zeros(8)
        .u16(0) // layer
        .u16(0) // alternate group
        .u16(volume)
        .zeros(2);
    let body = matrix(body)
        .u32(u32::from(width) << 16)
        .u32(u32::from(height) << 16);
    full(*b"tkhd", 0, TRACK_ENABLED_IN_MOVIE, &body.0)
}

/// A track's media: `timescale` ticks a second, handled as `handler` (its `name` ends in a zero),
/// with the media header `head` and the sample entry `entry`.
pub(super) fn mdia(
    timescale: u32,
    handler: [u8; 4],
    name: &[u8],
    head: &[u8],
    entry: &[u8],
) -> Vec<u8> {
    let mdhd = Body::default()
        .u32(0)
        .u32(0)
        .u32(timescale)
        .u32(0)
        .u16(UNDETERMINED)
        .u16(0);
    let hdlr = Body::default().u32(0).bytes(&handler).zeros(12).bytes(name);
    let url = full(*b"url ", 0, ALWAYS_ONE, &[]);
    let dref = full(*b"dref", 0, 0, &Body::default().u32(1).bytes(&url).0);
    let dinf = plain(*b"dinf", &dref);
    let minf = [head.to_vec(), dinf, stbl(entry)].concat();
    let parts = [
        full(*b"mdhd", 0, 0, &mdhd.0),
        full(*b"hdlr", 0, 0, &hdlr.0),
        plain(kinds::MINF, &minf),
    ];
    plain(kinds::MDIA, &parts.concat())
}

/// The picture's sample entry: its size, and for H.264 its parameters and its colours.
fn picture_entry(width: u16, height: u16, entry: Entry<'_>) -> Vec<u8> {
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
    let configuration = match entry {
        Entry::Avc(configuration) => configuration,
        Entry::Jpeg => return plain(kinds::JPEG, &visual.0),
    };
    let colours = Body::default()
        .bytes(b"nclx")
        .u16(PRIMARIES_BT709)
        .u16(TRANSFER_BT709)
        .u16(MATRIX_BT601)
        .bytes(&[LIMITED_RANGE]);
    let entry = visual
        .bytes(&plain(*b"avcC", configuration))
        .bytes(&plain(*b"colr", &colours.0));
    plain(kinds::AVC1, &entry.0)
}

/// The sample table: the sample entry, and no samples (they are in the fragments).
fn stbl(entry: &[u8]) -> Vec<u8> {
    let stsd = full(kinds::STSD, 0, 0, &Body::default().u32(1).bytes(entry).0);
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

/// That the samples are in fragments, with no defaults (each fragment says its own), for tracks up
/// to `last`.
fn mvex(last: u32) -> Vec<u8> {
    let each: Vec<u8> = (PICTURE..=last)
        .flat_map(|track| {
            let trex = Body::default().u32(track).u32(1).u32(0).u32(0).u32(0);
            full(*b"trex", 0, 0, &trex.0)
        })
        .collect();
    plain(*b"mvex", &each)
}
