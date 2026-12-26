// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One fragment of a recording: a `moof` that says for each track where its samples start, how
//! long each lasts, how large it is and whether decoding can start at it, and the `mdat` that holds
//! them, one track's after the other's (ISO/IEC 14496-12, 8.8.4 to 8.8.12).

use super::{Body, HEAD, full, kinds, plain};

/// `tfhd`'s flag: sample data offsets count from the `moof`'s start.
const DEFAULT_BASE_IS_MOOF: u32 = 0x02_0000;
/// `trun`'s flags: a data offset, then each sample's duration, size and flags.
const DATA_OFFSET: u32 = 0x1;
const SAMPLE_DURATIONS: u32 = 0x100;
const SAMPLE_SIZES: u32 = 0x200;
const SAMPLE_FLAGS: u32 = 0x400;
/// The flags every run here is written with, and the only ones read.
pub(super) const RUN_FLAGS: u32 = DATA_OFFSET | SAMPLE_DURATIONS | SAMPLE_SIZES | SAMPLE_FLAGS;
/// `tfdt`'s version with a 64-bit decode time.
const LONG_TIME: u8 = 1;
/// A key frame's sample flags: it depends on no other sample.
const KEY_FLAGS: u32 = 0x0200_0000;
/// Any other frame's: it depends on others, and decoding cannot start at it.
const OTHER_FLAGS: u32 = 0x0101_0000;

/// A sample ready to go in a fragment: its bytes (H.264 units after their lengths, or one AAC
/// unit), how many ticks of its track it lasts, and whether decoding can start at it (a key frame;
/// any unit of sound).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ready {
    pub bytes: Vec<u8>,
    pub duration: u32,
    pub key: bool,
}

/// The samples of one track in a fragment, the first decoded at `start` ticks of that track.
#[derive(Clone, Copy, Debug)]
pub(super) struct Run<'a> {
    pub track: u32,
    pub start: u64,
    pub samples: &'a [Ready],
}

/// What a `trun` says of a sample: its ticks, its size, and whether decoding can start at it.
type Row = (u32, u32, bool);

/// What a `traf` says of one track's samples: the track, when the first is decoded, and each one.
struct Table {
    track: u32,
    start: u64,
    rows: Vec<Row>,
}

impl Table {
    fn of(run: &Run) -> Self {
        let rows = run.samples.iter().map(|sample| {
            let size = u32::try_from(sample.bytes.len()).unwrap_or(u32::MAX);
            (sample.duration, size, sample.key)
        });
        Self {
            track: run.track,
            start: run.start,
            rows: rows.collect(),
        }
    }

    /// The bytes its samples take together.
    fn bytes(&self) -> usize {
        self.rows.iter().map(|(_, size, _)| *size as usize).sum()
    }
}

/// The bytes a fragment takes beside its samples' own, with as many samples a track as `counts`
/// says.
pub(super) fn overhead(counts: &[usize]) -> usize {
    let empty = |count: &usize| Table {
        track: 0,
        start: 0,
        rows: vec![(0, 0, false); *count],
    };
    moof(0, &counts.iter().map(empty).collect::<Vec<_>>()).len() + HEAD
}

/// Fragment `sequence` of `runs`, one a track.
pub(super) fn fragment(sequence: u32, runs: &[Run]) -> Vec<u8> {
    let tables: Vec<Table> = runs.iter().map(Table::of).collect();
    let mut bytes = moof(sequence, &tables);
    let data: Vec<u8> = runs
        .iter()
        .flat_map(|run| run.samples)
        .flat_map(|sample| sample.bytes.iter().copied())
        .collect();
    bytes.extend_from_slice(&plain(kinds::MDAT, &data));
    bytes
}

/// The `moof` of the samples `tables` list, which follow in one `mdat` in that order.
fn moof(sequence: u32, tables: &[Table]) -> Vec<u8> {
    let mfhd = full(*b"mfhd", 0, 0, &Body::default().u32(sequence).0);
    // A track's data offset is the moof's own size, the mdat's head and the tracks before it; the
    // moof's size does not depend on the offsets' values, so it is written once to learn it.
    let with = |first: usize| {
        let mut offset = first;
        let mut body = mfhd.clone();
        for table in tables {
            body.extend_from_slice(&traf(u32::try_from(offset).unwrap_or(u32::MAX), table));
            offset += table.bytes();
        }
        plain(kinds::MOOF, &body)
    };
    with(with(0).len() + HEAD)
}

/// One track's part of a `moof`, its samples `offset` bytes from the `moof`'s start.
fn traf(offset: u32, table: &Table) -> Vec<u8> {
    let track = Body::default().u32(table.track).0;
    let start = Body::default().u64(table.start).0;
    let parts = [
        full(kinds::TFHD, 0, DEFAULT_BASE_IS_MOOF, &track),
        full(kinds::TFDT, LONG_TIME, 0, &start),
        trun(offset, &table.rows),
    ];
    plain(kinds::TRAF, &parts.concat())
}

fn trun(offset: u32, rows: &[Row]) -> Vec<u8> {
    let count = u32::try_from(rows.len()).unwrap_or(u32::MAX);
    let mut body = Body::default().u32(count).u32(offset);
    for &(duration, size, key) in rows {
        body = body
            .u32(duration)
            .u32(size)
            .u32(if key { KEY_FLAGS } else { OTHER_FLAGS });
    }
    full(kinds::TRUN, 0, RUN_FLAGS, &body.0)
}
