// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The sound of a recording on this PC: Windows' encoder, and a whole recording's from its first
//! picture to its last.

use super::*;
use romevi_session::mp4::{AAC_LC_48000_STEREO, Sample, Writer, part_facts};
use romevi_session::screen::{SOUND_UNIT, TIMESCALE};
use std::time::{Duration, Instant};

/// A key frame with its parameter sets: a picture as far as the file goes.
const KEY: [u8; 18] = [
    0, 0, 1, 0x67, 66, 0, 30, 1, 0, 0, 1, 0x68, 0xCE, 0, 0, 1, 0x65, 9,
];

#[test]
fn this_pcs_sound_encoder_works_or_says_why_not() {
    let _com = Com::start();
    match aac::windows() {
        Ok(mut encoder) => {
            let unit = vec![0i16; SOUND_UNIT as usize * 2];
            let mut units = 0;
            for _ in 0..100 {
                units += encoder.unit(&unit).unwrap().len();
            }
            units += encoder.end().len();
            assert!((98..=102).contains(&units), "{units}");
        }
        Err(why) => assert!(why.starts_with("this PC has no sound encoder"), "{why}"),
    }
}

/// A second and a half with no title, no voice and no page: a track of silence as long as the picture.
#[test]
fn a_recordings_sound_has_no_gap_and_ends_with_its_picture() {
    let _alone = alone();
    let mut sound = match start() {
        Ok(sound) => sound,
        Err(why) => return eprintln!("not tested: {why}"),
    };
    let mut writer = Writer::h264(640, 360).with_sound(AAC_LC_48000_STEREO);
    let at = |ticks: u64| Sample {
        stream: KEY.to_vec(),
        at: ticks,
    };
    let begun = Instant::now();
    assert_eq!(
        sound.pump(begun, &mut writer),
        Ok(()),
        "before the first picture"
    );
    writer.push(at(0)).unwrap();
    sound.begin(begun);
    while begun.elapsed() < Duration::from_millis(1500) {
        std::thread::sleep(Duration::from_millis(100));
        sound.pump(Instant::now(), &mut writer).unwrap();
    }
    let half = u64::from(TIMESCALE) / 2;
    writer.push(at(2 * half)).unwrap();
    sound.finish(3 * half, &mut writer).unwrap();
    let parts = writer.finish(half as u32);
    let facts: Vec<_> = (0..)
        .zip(&parts)
        .map(|(number, part)| part_facts(part, number == 0).expect("a part a server keeps"))
        .collect();
    let end = facts.iter().filter_map(|facts| facts.end).max().unwrap();
    // The last unit of sound may reach over the picture's end by its own length: 21 ms.
    assert!((3 * half..3 * half + 1920).contains(&end), "{end}");
}
