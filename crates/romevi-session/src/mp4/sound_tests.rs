// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A recording's sound beside its picture.

use super::fragment::{Ready, Run, fragment, overhead};
use super::tests::{FRAME, sample};
use super::*;
use crate::record::PART_MAX;

/// Ticks of the picture a unit of sound lasts: 1024 samples of 48 000 a second.
const UNIT: u64 = 1920;
/// How far the sound is behind the picture in these tests, in ticks: 300 ms.
const BEHIND: u64 = 27_000;

/// The tracks each fragment of `part` holds, by the `tfhd` heads in it.
fn tracks(part: &[u8]) -> Vec<u8> {
    // The head's kind, its version and flags, and the last byte of the track's number.
    const LAST_BYTE: usize = 11;
    part.windows(4)
        .enumerate()
        .filter(|(_, window)| *window == kinds::TFHD)
        .map(|(start, _)| part[start + LAST_BYTE])
        .collect()
}

fn unit_of_sound() -> Vec<u8> {
    vec![7; 256]
}

#[test]
fn sound_goes_beside_the_picture_and_every_part_is_checked_good() {
    let mut writer = Writer::h264(640, 360).with_sound(AAC_LC_48000_STEREO);
    // A second and a half of both, the sound a little behind the picture.
    let mut units = 0;
    for frame in 0..45u64 {
        writer.push(sample(frame % 30 == 0, 500, frame)).unwrap();
        while (units + 1) * UNIT + BEHIND <= (frame + 1) * FRAME {
            writer.push_sound(unit_of_sound()).unwrap();
            units += 1;
        }
    }
    for _ in units..70 {
        writer.push_sound(unit_of_sound()).unwrap();
    }
    let parts = writer.finish(FRAME as u32);
    assert_eq!(part_facts(&parts[0], true).unwrap().end, None);
    let holds = |kind: &[u8; 4]| parts[0].windows(4).filter(|bytes| bytes == kind).count();
    assert_eq!((holds(b"trak"), holds(b"trex"), holds(b"mp4a")), (2, 2, 1));
    let found: Vec<_> = parts[1..].iter().map(|part| tracks(part)).collect();
    assert_eq!(found, [[1, 2], [1, 2]]);
    let ends: Vec<_> = parts[1..]
        .iter()
        .map(|part| part_facts(part, false).unwrap().end.unwrap())
        .collect();
    assert_eq!(ends, [30 * FRAME, 45 * FRAME], "the furthest of the two");
    let file = parts.concat();
    assert_eq!(file_end(&file), Some(45 * FRAME));
    // Cut anywhere, what is whole still reads as far as it goes.
    let whole = parts[0].len() + parts[1].len();
    for cut in [whole, whole + 1, file.len() - 1] {
        assert_eq!(file_end(&file[..cut]), Some(30 * FRAME), "cut at {cut}");
    }
}

#[test]
fn the_sounds_config_is_where_a_decoder_looks_for_it() {
    let track = sound::trak(AAC_LC_48000_STEREO);
    let at = track.windows(4).position(|kind| kind == b"esds").unwrap();
    let expected = [
        &[0, 0, 0, 0][..],                                           // version and flags
        &[3, 25, 0, 0, 0],                                           // the stream
        &[4, 17, 0x40, 0x15, 0, 0, 0, 0, 1, 0x77, 0, 0, 1, 0x77, 0], // the decoder
        &[5, 2, 0x11, 0x90],                                         // AAC LC, 48 kHz, stereo
        &[6, 1, 2],                                                  // the sync layer
    ]
    .concat();
    // The sample table's empty lists follow it.
    assert_eq!(track[at + 4..][..expected.len()], expected);
}

#[test]
fn sound_goes_on_alone_while_no_picture_comes_but_never_before_the_header() {
    let mut writer = Writer::h264(640, 360).with_sound(AAC_LC_48000_STEREO);
    for _ in 0..200 {
        writer.push_sound(unit_of_sound()).unwrap();
    }
    assert!(writer.take().is_empty(), "nothing before a key frame");
    writer.push(sample(true, 100, 0)).unwrap();
    writer.push(sample(false, 100, 1)).unwrap();
    for _ in 0..100 {
        writer.push_sound(unit_of_sound()).unwrap();
    }
    let parts = writer.take();
    assert!(part_facts(&parts[0], true).is_some());
    assert_eq!(tracks(&parts[1]), [2]);
    let end = part_facts(&parts[1], false).unwrap().end;
    assert_eq!(end, Some(201 * UNIT));
    let rest = writer.finish(FRAME as u32);
    let last = rest.last().unwrap();
    assert_eq!(part_facts(last, false).unwrap().end, Some(300 * UNIT));
}

#[test]
fn a_recording_without_a_sound_track_takes_no_sound() {
    let mut writer = Writer::h264(640, 360);
    writer.push(sample(true, 100, 0)).unwrap();
    writer.push_sound(unit_of_sound()).unwrap();
    let parts = writer.finish(FRAME as u32);
    assert_eq!(parts.len(), 2);
    assert_eq!(tracks(&parts[1]), [1]);
}

#[test]
fn sound_that_does_not_fit_beside_a_large_picture_gets_a_part_of_its_own() {
    let mut writer = Writer::h264(1280, 720).with_sound(AAC_LC_48000_STEREO);
    let large = PART_MAX - overhead(&[1]) - 100;
    writer.push(sample(true, large, 0)).unwrap();
    for _ in 0..10 {
        writer.push_sound(unit_of_sound()).unwrap();
    }
    let parts = writer.finish(FRAME as u32);
    assert!(parts.iter().all(|part| part.len() <= PART_MAX));
    let found: Vec<_> = parts[1..].iter().map(|part| tracks(part)).collect();
    assert_eq!(found, [[2], [1]]);
    for part in &parts[1..] {
        assert!(part_facts(part, false).is_some());
    }
}

#[test]
fn runs_that_do_not_describe_their_bytes_are_refused() {
    let ready = |size: usize| Ready {
        bytes: vec![1; size],
        duration: 1024,
        key: true,
    };
    let (picture, units) = ([ready(9)], [ready(5), ready(6)]);
    let good = [run(PICTURE, &picture), run(SOUND, &units)];
    let good = fragment(1, &good);
    assert_eq!(part_facts(&good, false).unwrap().end, Some(2 * UNIT));
    for bad in [
        fragment(1, &[run(SOUND, &units), run(PICTURE, &picture)]),
        fragment(1, &[run(SOUND, &units), run(SOUND, &units)]),
        fragment(1, &[run(3, &units)]),
        fragment(1, &[run(PICTURE, &[])]),
        fragment(1, &[]),
    ] {
        assert!(part_facts(&bad, false).is_none());
    }
    // Every number of a run's table counts: the flags, the count, the offset, a sample's size.
    let trun = good
        .windows(4)
        .rposition(|kind| kind == kinds::TRUN)
        .unwrap();
    for number in [4, 8, 12, 20] {
        let mut wrong = good.clone();
        wrong[trun + number + 3] ^= 1;
        assert!(part_facts(&wrong, false).is_none(), "at {number}");
    }
}

fn run(track: u32, samples: &[Ready]) -> Run<'_> {
    Run {
        track,
        start: 0,
        samples,
    }
}
