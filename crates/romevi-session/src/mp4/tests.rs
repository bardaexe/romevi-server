// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::fragment::{Ready, Run, fragment};
use super::read::head;
use super::*;
use crate::record::PART_MAX;

/// A sequence parameter set (Baseline, level 3.0) and a picture parameter set, as an encoder
/// gives them: only their first bytes matter here.
const SPS: [u8; 5] = [0x67, 66, 0xC0, 30, 0xDA];
const PPS: [u8; 4] = [0x68, 0xCE, 0x3C, 0x80];
/// Ticks a frame at 30 frames a second.
pub(super) const FRAME: u64 = 3000;

/// An access unit: a key frame with the parameter sets before it (four-byte start codes), or
/// another frame (three-byte ones), its slice `size` bytes.
fn unit(key: bool, size: usize) -> Vec<u8> {
    let mut stream = Vec::new();
    if key {
        for set in [&SPS[..], &PPS[..]] {
            stream.extend_from_slice(&[0, 0, 0, 1]);
            stream.extend_from_slice(set);
        }
        stream.extend_from_slice(&[0, 0, 0, 1, 0x65]);
    } else {
        stream.extend_from_slice(&[0, 0, 1, 0x41]);
    }
    stream.extend(std::iter::repeat_n(0x5A, size.saturating_sub(1)));
    stream
}

pub(super) fn sample(key: bool, size: usize, frame: u64) -> Sample {
    Sample {
        stream: unit(key, size),
        at: frame * FRAME,
    }
}

#[test]
fn a_fragment_is_written_byte_for_byte() {
    let ready = Ready {
        bytes: vec![0, 0, 0, 2, 0x65, 0x88],
        duration: 6000,
        key: true,
    };
    let run = Run {
        track: PICTURE,
        start: 0,
        samples: &[ready],
    };
    let bytes = fragment(1, &[run]);
    let expected: Vec<u8> = [
        &[0, 0, 0, 100][..],
        b"moof",
        &[0, 0, 0, 16],
        b"mfhd",
        &[0, 0, 0, 0],
        &[0, 0, 0, 1],
        &[0, 0, 0, 76],
        b"traf",
        &[0, 0, 0, 16],
        b"tfhd",
        &[0, 2, 0, 0],
        &[0, 0, 0, 1],
        &[0, 0, 0, 20],
        b"tfdt",
        &[1, 0, 0, 0],
        &[0; 8],
        &[0, 0, 0, 32],
        b"trun",
        &[0, 0, 7, 1],
        &[0, 0, 0, 1],
        &[0, 0, 0, 108],
        &[0, 0, 0x17, 0x70],
        &[0, 0, 0, 6],
        &[2, 0, 0, 0],
        &[0, 0, 0, 14],
        b"mdat",
        &[0, 0, 0, 2, 0x65, 0x88],
    ]
    .concat();
    assert_eq!(bytes, expected);
    assert_eq!(file_end(&bytes), Some(6000));
    assert_eq!(file_end(&bytes[..bytes.len() - 1]), None, "not a whole one");
    assert_eq!(part_facts(&bytes, false), Some(Facts { end: Some(6000) }));
}

#[test]
fn units_lose_their_start_codes_and_samples_their_parameter_sets() {
    let stream = unit(true, 4);
    let found = avc::units(&stream);
    assert_eq!(
        found,
        vec![&SPS[..], &PPS[..], &[0x65, 0x5A, 0x5A, 0x5A][..]]
    );
    let (bytes, key) = avc::sample(&stream);
    assert!(key);
    assert_eq!(bytes, [0, 0, 0, 4, 0x65, 0x5A, 0x5A, 0x5A]);
    let (_, key) = avc::sample(&unit(false, 4));
    assert!(!key);
}

#[test]
fn the_configuration_carries_the_parameter_sets_and_highs_extension() {
    let mut sets = ParameterSets::default();
    sets.learn(&unit(false, 3));
    assert!(!sets.ready());
    sets.learn(&unit(true, 3));
    let body = sets.configuration().unwrap();
    assert_eq!(&body[..6], [1, 66, 0xC0, 30, 0xFF, 0xE1]);
    assert_eq!(body.len(), 6 + 2 + SPS.len() + 1 + 2 + PPS.len());
    let mut high = ParameterSets::default();
    let mut stream = vec![0, 0, 1, 0x67, 100, 0, 40, 0xAC];
    stream.extend_from_slice(&[0, 0, 1]);
    stream.extend_from_slice(&PPS);
    high.learn(&stream);
    let body = high.configuration().unwrap();
    assert_eq!(&body[body.len() - 4..], [0xFD, 0xF8, 0xF8, 0]);
}

#[test]
fn a_recording_starts_at_its_first_key_frame_and_every_part_is_checked_good() {
    let mut writer = Writer::new(640, 360);
    writer.push(sample(false, 100, 0)).unwrap();
    assert!(writer.take().is_empty(), "nothing before a key frame");
    for frame in 1..=70 {
        writer.push(sample(frame % 60 == 1, 500, frame)).unwrap();
    }
    let mut parts = writer.take();
    parts.extend(writer.finish(FRAME as u32));
    let header = part_facts(&parts[0], true).expect("the header");
    assert_eq!(header.end, None);
    assert!(
        part_facts(&parts[0], false).is_none(),
        "a header is only first"
    );
    let ends: Vec<u64> = parts[1..]
        .iter()
        .map(|part| part_facts(part, false).and_then(|facts| facts.end).unwrap())
        .collect();
    // A second a fragment (30 frames), a new one at the key frame of frame 61, then the rest.
    assert_eq!(ends, vec![30 * FRAME, 60 * FRAME, 70 * FRAME]);
    assert!(parts.iter().all(|part| part.len() <= PART_MAX));
}

#[test]
fn large_frames_make_more_fragments_and_one_too_large_is_refused() {
    let mut writer = Writer::new(1280, 720);
    let big = PART_MAX / 3;
    for frame in 0..10 {
        writer.push(sample(frame == 0, big, frame)).unwrap();
    }
    let parts = writer.finish(FRAME as u32);
    assert!(parts.len() > 4);
    for part in &parts[1..] {
        assert!(part.len() <= PART_MAX);
        assert!(part_facts(part, false).is_some());
    }
    let mut writer = Writer::new(1280, 720);
    assert_eq!(writer.push(sample(true, PART_MAX, 0)), Err(TooLarge));
}

#[test]
fn a_cut_box_or_boxes_out_of_order_are_refused() {
    let mut writer = Writer::new(640, 360);
    writer.push(sample(true, 100, 0)).unwrap();
    let mut parts = writer.finish(FRAME as u32);
    let fragment = parts.pop().unwrap();
    let header = parts.pop().unwrap();
    assert!(part_facts(&fragment[..fragment.len() - 1], false).is_none());
    assert!(part_facts(&[], false).is_none());
    assert!(part_facts(&fragment, true).is_none(), "no header first");
    let both = [header.clone(), fragment.clone()].concat();
    assert_eq!(part_facts(&both, true).unwrap().end, Some(FRAME));
    let (moof_size, mdat) = (head(&fragment).unwrap().1, &fragment[..]);
    let swapped = [&mdat[moof_size..], &mdat[..moof_size]].concat();
    assert!(part_facts(&swapped, false).is_none(), "mdat before moof");
    let mut zero = fragment.clone();
    zero[..4].copy_from_slice(&[0; 4]);
    assert!(
        part_facts(&zero, false).is_none(),
        "a box to the end of the file"
    );
}

/// A file a changed game could write: nothing but box heads, each of which starts a walk to the end. The
/// server reads it while its resources wait.
#[test]
fn a_file_made_to_be_slow_is_given_up() {
    let small = |kind: &[u8; 4]| [&8u32.to_be_bytes()[..], kind].concat();
    let mut heads = small(b"moof").repeat(64 * 1024);
    heads.extend(small(b"junk"));
    assert_eq!(file_end(&heads), None);
    // Each inside the one before, all ending where a `mdat` begins.
    let mut nested = Vec::new();
    let depth = 32 * 1024;
    for level in 0..depth {
        nested.extend(((depth - level) as u32 * 8).to_be_bytes());
        nested.extend(b"moof");
    }
    nested.extend(small(b"mdat"));
    assert_eq!(file_end(&nested), None);
}
