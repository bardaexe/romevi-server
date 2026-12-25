// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One fragment of a recording: a `moof` that says where its samples start, how long each
//! lasts, how large it is and whether it is a key frame, and the `mdat` that holds them
//! (ISO/IEC 14496-12, 8.8.4 to 8.8.12).

use super::{Body, HEAD, TRACK, full, kinds, plain};

/// `tfhd`'s flag: sample data offsets count from the `moof`'s start.
const DEFAULT_BASE_IS_MOOF: u32 = 0x02_0000;
/// `trun`'s flags: a data offset, then each sample's duration, size and flags.
const DATA_OFFSET: u32 = 0x1;
pub(super) const SAMPLE_DURATIONS: u32 = 0x100;
pub(super) const SAMPLE_SIZES: u32 = 0x200;
pub(super) const SAMPLE_FLAGS: u32 = 0x400;
/// `trun`'s flag: one set of flags for the first sample only.
pub(super) const FIRST_SAMPLE_FLAGS: u32 = 0x4;
/// `tfdt`'s version with a 64-bit decode time.
const LONG_TIME: u8 = 1;
/// A key frame's sample flags: it depends on no other sample.
const KEY_FLAGS: u32 = 0x0200_0000;
/// Any other frame's: it depends on others, and decoding cannot start at it.
const OTHER_FLAGS: u32 = 0x0101_0000;

/// A sample ready to go in a fragment: its bytes (H.264 units after their lengths), how many
/// ticks it lasts, and whether it is a key frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ready {
    pub bytes: Vec<u8>,
    pub duration: u32,
    pub key: bool,
}

/// The bytes a fragment of `samples` samples takes beside the samples' own.
pub(super) fn overhead(samples: usize) -> usize {
    moof(0, 0, &vec![(0, 0, false); samples]).len() + HEAD
}

/// Fragment `sequence` of `samples`, the first decoded at `start` ticks.
pub(super) fn fragment(sequence: u32, start: u64, samples: &[Ready]) -> Vec<u8> {
    let table: Vec<(u32, u32, bool)> = samples
        .iter()
        .map(|sample| {
            let size = u32::try_from(sample.bytes.len()).unwrap_or(u32::MAX);
            (sample.duration, size, sample.key)
        })
        .collect();
    let mut bytes = moof(sequence, start, &table);
    let data: Vec<u8> = samples
        .iter()
        .flat_map(|sample| sample.bytes.iter().copied())
        .collect();
    bytes.extend_from_slice(&plain(kinds::MDAT, &data));
    bytes
}

/// The `moof` of samples `table` (duration, size, key frame).
fn moof(sequence: u32, start: u64, table: &[(u32, u32, bool)]) -> Vec<u8> {
    let mfhd = full(*b"mfhd", 0, 0, &Body::default().u32(sequence).0);
    let tfhd = full(
        *b"tfhd",
        0,
        DEFAULT_BASE_IS_MOOF,
        &Body::default().u32(TRACK).0,
    );
    let tfdt = full(kinds::TFDT, LONG_TIME, 0, &Body::default().u64(start).0);
    // The data offset is the moof's own size and the mdat's head; the moof's size does not
    // depend on the offset's value, so it is written once with none to learn it.
    let with = |offset: u32| {
        let traf = [tfhd.clone(), tfdt.clone(), trun(offset, table)].concat();
        plain(
            kinds::MOOF,
            &[mfhd.clone(), plain(kinds::TRAF, &traf)].concat(),
        )
    };
    let size = with(0).len() + HEAD;
    with(u32::try_from(size).unwrap_or(u32::MAX))
}

fn trun(offset: u32, table: &[(u32, u32, bool)]) -> Vec<u8> {
    let count = u32::try_from(table.len()).unwrap_or(u32::MAX);
    let mut body = Body::default().u32(count).u32(offset);
    for &(duration, size, key) in table {
        body = body
            .u32(duration)
            .u32(size)
            .u32(if key { KEY_FLAGS } else { OTHER_FLAGS });
    }
    let flags = DATA_OFFSET | SAMPLE_DURATIONS | SAMPLE_SIZES | SAMPLE_FLAGS;
    full(kinds::TRUN, 0, flags, &body.0)
}
