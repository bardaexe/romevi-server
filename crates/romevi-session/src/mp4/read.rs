// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's side: whether a part of a screen recording is what a game writes (whole boxes,
//! in the order [`super`] says), and how far into the recording it reaches.

use super::fragment::{FIRST_SAMPLE_FLAGS, SAMPLE_DURATIONS, SAMPLE_FLAGS, SAMPLE_SIZES};
use super::{HEAD, kinds};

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
fn boxes(mut bytes: &[u8]) -> Option<Vec<([u8; 4], &[u8])>> {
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

/// Where the fragment whose whole `moof` box is `moof` ends, in ticks: when it starts and how
/// long its samples last. None when it does not say both.
pub fn fragment_end(moof: &[u8]) -> Option<u64> {
    match head(moof)? {
        (kinds::MOOF, size) if size == moof.len() => moof_end(&moof[HEAD..]),
        _ => None,
    }
}

fn moof_end(body: &[u8]) -> Option<u64> {
    let (_, traf) = boxes(body)?
        .into_iter()
        .find(|(kind, _)| *kind == kinds::TRAF)?;
    let inside = boxes(traf)?;
    let find = |wanted: [u8; 4]| {
        inside
            .iter()
            .find(|(kind, _)| *kind == wanted)
            .map(|(_, body)| *body)
    };
    let start = decode_time(find(kinds::TFDT)?)?;
    start.checked_add(durations(find(kinds::TRUN)?)?)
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

/// The ticks a `trun`'s samples last together; none when it does not say each one's.
fn durations(body: &[u8]) -> Option<u64> {
    let flags = u32::from_be_bytes([0, *body.get(1)?, *body.get(2)?, *body.get(3)?]);
    if flags & SAMPLE_DURATIONS == 0 {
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
    let each = [
        SAMPLE_DURATIONS,
        SAMPLE_SIZES,
        SAMPLE_FLAGS,
        SAMPLE_COMPOSITION,
    ]
    .iter()
    .filter(|field| flags & **field != 0)
    .count()
        * FIELD;
    let table = body.get(at..)?;
    let count = usize::try_from(count).ok()?;
    if table.len() != count.checked_mul(each)? {
        return None;
    }
    // The duration is the first field of each sample.
    let total = table
        .chunks_exact(each)
        .map(|sample| {
            u64::from(u32::from_be_bytes([
                sample[0], sample[1], sample[2], sample[3],
            ]))
        })
        .sum();
    Some(total)
}
