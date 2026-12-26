// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's side: whether a part of a screen recording is what a game writes (whole boxes,
//! in the order [`super`] says), how far into the recording it reaches, and which codec its
//! first part names.

use super::fragment::{FIRST_SAMPLE_FLAGS, SAMPLE_DURATIONS, SAMPLE_FLAGS, SAMPLE_SIZES};
use super::{Codec, HEAD, kinds};

/// The bytes of a full box's version and flags.
const VERSION_AND_FLAGS: usize = 4;
/// `trun`'s flags: a data offset, and each sample's composition offset.
const DATA_OFFSET: u32 = 0x1;
const SAMPLE_COMPOSITION: u32 = 0x800;
/// The bytes of each field `trun` may carry for a sample or once.
const FIELD: usize = 4;

/// What a part says of its recording.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// Where its last fragment ends, in ticks of [`crate::screen::TIMESCALE`]; none for a part
    /// with no fragment.
    pub end: Option<u64>,
}

/// The type and size of the box `bytes` start with, if its head is there and says a size this
/// format uses (at least a head; neither "to the end" nor a 64-bit size).
pub fn head(bytes: &[u8]) -> Option<([u8; 4], usize)> {
    let size = u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?);
    let kind: [u8; 4] = bytes.get(4..HEAD)?.try_into().ok()?;
    let size = usize::try_from(size).ok()?;
    (size >= HEAD).then_some((kind, size))
}

/// The boxes `bytes` are, one after another and exactly: each one's type and body.
pub(super) fn boxes(mut bytes: &[u8]) -> Option<Vec<([u8; 4], &[u8])>> {
    let mut found = Vec::new();
    while !bytes.is_empty() {
        let (kind, size) = head(bytes)?;
        let whole = bytes.get(..size)?;
        found.push((kind, &whole[HEAD..]));
        bytes = &bytes[size..];
    }
    Some(found)
}

/// Whether `bytes` are a part a game writes, the first of its recording or not, and what it
/// says: none when it is not one.
pub fn part_facts(bytes: &[u8], first: bool) -> Option<Facts> {
    let found = boxes(bytes)?;
    let mut rest = &found[..];
    if first {
        match rest {
            [(kinds::FTYP, _), (kinds::MOOV, _), after @ ..] => rest = after,
            _ => return None,
        }
    } else if rest.is_empty() {
        return None;
    }
    let mut facts = Facts::default();
    for pair in rest.chunks(2) {
        let [(kinds::MOOF, moof), (kinds::MDAT, _)] = pair else {
            return None;
        };
        facts.end = Some(moof_end(moof)?);
    }
    Some(facts)
}

/// The codec a recording's first part names: the type of the first sample entry of its track
/// (`moov` > `trak` > `mdia` > `minf` > `stbl` > `stsd`). None when the part has no such entry
/// or it is of a codec a recording is never in.
pub fn codec(first_part: &[u8]) -> Option<Codec> {
    let found = boxes(first_part)?;
    let mut body = found
        .iter()
        .find(|(kind, _)| *kind == kinds::MOOV)
        .map(|(_, body)| *body)?;
    for wanted in [
        kinds::TRAK,
        kinds::MDIA,
        kinds::MINF,
        kinds::STBL,
        kinds::STSD,
    ] {
        body = child(body, wanted)?;
    }
    // A full box's version and flags, the number of entries, then the entries.
    let entries = body.get(VERSION_AND_FLAGS + FIELD..)?;
    let (entry, _) = head(entries)?;
    [Codec::H264, Codec::Jpeg]
        .into_iter()
        .find(|codec| codec.entry() == entry)
}

/// The body of the first box of `wanted` among those `body` is made of.
pub(super) fn child(body: &[u8], wanted: [u8; 4]) -> Option<&[u8]> {
    boxes(body)?
        .into_iter()
        .find(|(kind, _)| *kind == wanted)
        .map(|(_, body)| body)
}

/// Where the fragment whose whole `moof` box is `moof` ends, in ticks: when it starts and how
/// long its samples last. None when it does not say both.
pub fn fragment_end(moof: &[u8]) -> Option<u64> {
    match head(moof)? {
        (kinds::MOOF, size) if size == moof.len() => moof_end(&moof[HEAD..]),
        _ => None,
    }
}

fn moof_end(body: &[u8]) -> Option<u64> {
    let traf = child(body, kinds::TRAF)?;
    let start = decode_time(child(traf, kinds::TFDT)?)?;
    let durations = trun_column(child(traf, kinds::TRUN)?, SAMPLE_DURATIONS)?;
    start.checked_add(durations.into_iter().map(u64::from).sum())
}

/// A `tfdt`'s decode time.
fn decode_time(body: &[u8]) -> Option<u64> {
    let version = *body.first()?;
    let time = body.get(VERSION_AND_FLAGS..)?;
    match version {
        0 => Some(u64::from(u32::from_be_bytes(
            time.get(..4)?.try_into().ok()?,
        ))),
        1 => Some(u64::from_be_bytes(time.get(..8)?.try_into().ok()?)),
        _ => None,
    }
}

/// One field of every sample a `trun` (the body `body`) lists: `field` is its flag
/// ([`SAMPLE_DURATIONS`], [`SAMPLE_SIZES`]). None when the `trun` does not give it for each
/// sample, or its table is not as long as it says.
pub(super) fn trun_column(body: &[u8], field: u32) -> Option<Vec<u32>> {
    let flags = u32::from_be_bytes([0, *body.get(1)?, *body.get(2)?, *body.get(3)?]);
    if flags & field == 0 {
        return None;
    }
    let mut at = VERSION_AND_FLAGS;
    let count = u32::from_be_bytes(body.get(at..at + FIELD)?.try_into().ok()?);
    at += FIELD;
    for once in [DATA_OFFSET, FIRST_SAMPLE_FLAGS] {
        if flags & once != 0 {
            at += FIELD;
        }
    }
    // Each sample's fields come in this order, those its flags name.
    let present: Vec<u32> = [
        SAMPLE_DURATIONS,
        SAMPLE_SIZES,
        SAMPLE_FLAGS,
        SAMPLE_COMPOSITION,
    ]
    .into_iter()
    .filter(|each| flags & each != 0)
    .collect();
    let column = present.iter().position(|each| *each == field)? * FIELD;
    let each = present.len() * FIELD;
    let table = body.get(at..)?;
    let count = usize::try_from(count).ok()?;
    if table.len() != count.checked_mul(each)? {
        return None;
    }
    let values = table
        .chunks_exact(each)
        .map(|sample| {
            let value = &sample[column..column + FIELD];
            u32::from_be_bytes([value[0], value[1], value[2], value[3]])
        })
        .collect();
    Some(values)
}
