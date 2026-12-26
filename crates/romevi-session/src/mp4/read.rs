// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's side: whether a part of a screen recording is what a game writes (whole boxes,
//! in the order [`super`] says), how far into the recording it reaches, and which codec its
//! first part names.

use super::fragment::RUN_FLAGS;
use super::{Codec, HEAD, PICTURE, SOUND, kinds, sound};
use crate::record::PART_MAX;

/// The bytes of a full box's version and flags.
const VERSION_AND_FLAGS: usize = 4;
/// The bytes of a number in a box, and of a sample in a `trun`: its ticks, its size and its flags.
const FIELD: usize = 4;
const SAMPLE: usize = 3 * FIELD;

/// How many times its own length [`file_end`] looks at of a file's end at most: a recording of ours takes
/// one, and a few more for bytes in a picture that look like a box.
const WALKED: usize = 8;

/// What a part says of its recording.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// Where it ends, in ticks of [`crate::screen::TIMESCALE`]: the furthest any track of its
    /// fragments reaches; none for a part with no fragment.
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
        let [(kinds::MOOF, moof), (kinds::MDAT, data)] = pair else {
            return None;
        };
        facts.end = facts.end.max(Some(moof_end(moof, data.len())?));
    }
    Some(facts)
}

/// The codec a recording's first part names: the type of the first sample entry of its first track,
/// the picture's (`moov` > `trak` > `mdia` > `minf` > `stbl` > `stsd`). None when the part has no
/// such entry or it is of a codec a recording is never in.
pub fn codec(first_part: &[u8]) -> Option<Codec> {
    let mut body = child(first_part, kinds::MOOV)?;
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
fn child(body: &[u8], wanted: [u8; 4]) -> Option<&[u8]> {
    boxes(body)?
        .into_iter()
        .find(|(kind, _)| *kind == wanted)
        .map(|(_, body)| body)
}

/// The sizes of the picture's samples in the fragment whose `moof` has `body`, one [`part_facts`]
/// takes: they are the first bytes of its `mdat`. Empty for a fragment of sound alone.
pub(super) fn picture_sizes(body: &[u8]) -> Option<Vec<usize>> {
    let traf = child(body, kinds::TRAF)?;
    if number(child(traf, kinds::TFHD)?, VERSION_AND_FLAGS)? != PICTURE {
        return Some(Vec::new());
    }
    let samples = child(traf, kinds::TRUN)?.get(VERSION_AND_FLAGS + 2 * FIELD..)?;
    samples
        .as_chunks::<SAMPLE>()
        .0
        .iter()
        .map(|sample| usize::try_from(number(sample, FIELD)?).ok())
        .collect()
}

/// How far the whole fragments in `tail` reach, in ticks. `tail` is a recording's end, from
/// anywhere in it: reading starts at the first `moof` from which whole boxes follow one another to
/// the end, or to one cut off there.
///
/// Bytes that only look like a `moof` start a walk of their own, and a game that was changed can write a
/// file of nothing else: the bytes looked at are bounded ([`WALKED`]).
pub fn file_end(tail: &[u8]) -> Option<u64> {
    let kind_at = HEAD - kinds::MOOF.len();
    let mut budget = tail.len().saturating_mul(WALKED);
    tail.windows(HEAD)
        .enumerate()
        .filter(|(_, bytes)| bytes[kind_at..] == kinds::MOOF)
        .find_map(|(at, _)| furthest(&tail[at..], &mut budget))
        .flatten()
}

/// How far the whole fragments of `bytes`, which start with a `moof`, reach: none when they are not
/// a recording's boxes, and an inner none when no fragment of theirs is whole, or when `budget`, the
/// bytes that may still be looked at, is used up.
fn furthest(mut bytes: &[u8], budget: &mut usize) -> Option<Option<u64>> {
    let (mut last, mut fragment) = (None, None);
    while let Some((kind, size)) = head(bytes) {
        // A fragment is never larger than a part, so neither is a box of it.
        if (kind != kinds::MOOF && kind != kinds::MDAT) || size > PART_MAX {
            return None;
        }
        let Some(whole) = bytes.get(..size) else {
            return Some(last);
        };
        // A `mdat`'s bytes are only passed over.
        let looked_at = if kind == kinds::MOOF { size } else { HEAD };
        let Some(left) = budget.checked_sub(looked_at) else {
            return Some(None);
        };
        *budget = left;
        if kind == kinds::MOOF {
            fragment = Some(&whole[HEAD..]);
        } else {
            last = last.max(Some(moof_end(fragment.take()?, size - HEAD)?));
        }
        bytes = &bytes[size..];
    }
    (bytes.len() < HEAD).then_some(last)
}

/// Where the fragment whose `moof` has `body` ends, its `mdat` holding `data` bytes: the furthest
/// of its tracks, in the picture's ticks. None when it is not one a game writes: each track at most
/// once, the picture first, and their samples one after another exactly the `mdat`.
fn moof_end(body: &[u8], data: usize) -> Option<u64> {
    let mut offset = HEAD.checked_add(body.len())?.checked_add(HEAD)?;
    let all = offset.checked_add(data)?;
    let (mut last_track, mut end) = (0, None);
    for (kind, traf) in boxes(body)? {
        if kind != kinds::TRAF {
            continue;
        }
        let run = run(traf)?;
        if run.track <= last_track || run.offset != offset {
            return None;
        }
        let reached = match run.track {
            PICTURE => run.end,
            SOUND => sound::in_picture_ticks(run.end)?,
            _ => return None,
        };
        end = end.max(Some(reached));
        last_track = run.track;
        offset = offset.checked_add(run.bytes)?;
    }
    end.filter(|_| offset == all)
}

/// What one track's part of a `moof` says: its track, where its samples end in that track's ticks,
/// where their bytes start, counted from the `moof`, and how many they are.
struct Run {
    track: u32,
    end: u64,
    offset: usize,
    bytes: usize,
}

fn run(traf: &[u8]) -> Option<Run> {
    let inside = boxes(traf)?;
    let find = |wanted: [u8; 4]| {
        inside
            .iter()
            .find(|(kind, _)| *kind == wanted)
            .map(|(_, body)| *body)
    };
    let track = number(find(kinds::TFHD)?, VERSION_AND_FLAGS)?;
    let mut end = decode_time(find(kinds::TFDT)?)?;
    let table = find(kinds::TRUN)?;
    if number(table, 0)? != RUN_FLAGS {
        return None;
    }
    let count = usize::try_from(number(table, VERSION_AND_FLAGS)?).ok()?;
    let offset = usize::try_from(number(table, VERSION_AND_FLAGS + FIELD)?).ok()?;
    let samples = table.get(VERSION_AND_FLAGS + 2 * FIELD..)?;
    if count == 0 || samples.len() != count.checked_mul(SAMPLE)? {
        return None;
    }
    let mut bytes = 0usize;
    for sample in samples.as_chunks::<SAMPLE>().0 {
        end = end.checked_add(u64::from(number(sample, 0)?))?;
        bytes = bytes.checked_add(usize::try_from(number(sample, FIELD)?).ok()?)?;
    }
    Some(Run {
        track,
        end,
        offset,
        bytes,
    })
}

/// The big-endian number at `at` in `body`.
fn number(body: &[u8], at: usize) -> Option<u32> {
    let bytes = body.get(at..at.checked_add(FIELD)?)?;
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}

/// A `tfdt`'s decode time.
fn decode_time(body: &[u8]) -> Option<u64> {
    let time = body.get(VERSION_AND_FLAGS..)?;
    match *body.first()? {
        0 => number(time, 0).map(u64::from),
        1 => Some(u64::from_be_bytes(time.get(..8)?.try_into().ok()?)),
        _ => None,
    }
}
