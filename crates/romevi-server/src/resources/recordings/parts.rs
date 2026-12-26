// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether a part from a game is what its kind of recording writes, and how far into the
//! recording it reaches: whole Ogg pages for a voice recording (`romevi_session::record`),
//! whole MP4 boxes for a screen recording (`romevi_session::mp4`), whose first part names a
//! codec a recording is in and, for Motion JPEG, whose every frame is a whole picture.

use super::Of;
use romevi_session::mp4::Codec;
use romevi_session::{mp4, record, screen};

/// Samples a second of a voice recording (Opus, RFC 7845).
const OPUS_RATE: f64 = 48_000.0;

/// What a part says of its recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Checked {
    /// How far it reaches (Opus samples, or ticks of a screen recording), when it says.
    pub(super) reached: Option<u64>,
    /// The codec a screen recording's first part names.
    pub(super) codec: Option<Codec>,
}

/// What a part of a recording of `of` is: none when it is not what a game writes. `known` is
/// the codec its first part named, and `first` whether nothing of the recording was kept
/// before it.
pub(super) fn check(of: Of, bytes: &[u8], first: bool, known: Option<Codec>) -> Option<Checked> {
    match of {
        Of::Voice => record::ogg_pages(bytes).then(|| Checked {
            reached: record::ogg_last_granule(bytes),
            codec: None,
        }),
        Of::Screen(..) => screen_part(bytes, first, known),
    }
}

fn screen_part(bytes: &[u8], first: bool, known: Option<Codec>) -> Option<Checked> {
    let facts = mp4::part_facts(bytes, first)?;
    let codec = match (first, known) {
        (true, _) => mp4::codec(bytes)?,
        (false, Some(codec)) => codec,
        (false, None) => return None,
    };
    if codec == Codec::Jpeg && !mp4::jpeg_samples(bytes) {
        return None;
    }
    Some(Checked {
        reached: facts.end,
        codec: first.then_some(codec),
    })
}

/// The seconds `reached` is in a recording of `of`.
pub(super) fn seconds(of: Of, reached: u64) -> f64 {
    match of {
        Of::Voice => reached as f64 / OPUS_RATE,
        Of::Screen(..) => reached as f64 / f64::from(screen::TIMESCALE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::screen::Video;

    /// An H.264 key frame with its parameter sets.
    const KEY: [u8; 18] = [
        0, 0, 1, 0x67, 66, 0, 30, 1, 0, 0, 1, 0x68, 0xCE, 0, 0, 1, 0x65, 9,
    ];
    /// A stand-in JPEG picture: its first and last markers, filler between.
    const PICTURE: [u8; 8] = [0xFF, 0xD8, 9, 9, 9, 9, 0xFF, 0xD9];

    #[test]
    fn each_kind_takes_only_its_own_parts() {
        let screen = Of::Screen(Video::default(), false);
        let mut writer = mp4::Writer::h264(320, 180);
        let key = KEY.to_vec();
        writer.push(mp4::Sample { stream: key, at: 0 }).unwrap();
        let parts = writer.finish(9000);
        let first = check(screen, &parts[0], true, None).unwrap();
        assert_eq!((first.reached, first.codec), (None, Some(Codec::H264)));
        let later = check(screen, &parts[1], false, Some(Codec::H264)).unwrap();
        assert_eq!((later.reached, later.codec), (Some(9000), None));
        assert_eq!(
            check(screen, &parts[1], true, None),
            None,
            "the header first"
        );
        assert_eq!(check(Of::Voice, &parts[1], false, None), None);
        assert_eq!(seconds(screen, 45_000), 0.5);
        assert_eq!(seconds(Of::Voice, 24_000), 0.5);
    }

    #[test]
    fn a_jpeg_first_part_gives_its_codec_and_a_broken_picture_is_refused() {
        let screen = Of::Screen(Video::default(), false);
        let mut writer = mp4::Writer::jpeg(320, 180);
        for frame in 0..3 {
            let stream = PICTURE.to_vec();
            writer
                .push(mp4::Sample {
                    stream,
                    at: frame * 6000,
                })
                .unwrap();
        }
        let parts = writer.finish(6000);
        let first = check(screen, &parts[0], true, None).unwrap();
        assert_eq!(first.codec, Some(Codec::Jpeg));
        let later = check(screen, &parts[1], false, Some(Codec::Jpeg)).unwrap();
        assert_eq!(later.reached, Some(18_000));
        let mut broken = parts[1].clone();
        let last = broken.len() - 1;
        broken[last] = 0;
        assert!(
            mp4::part_facts(&broken, false).is_some(),
            "whole boxes still"
        );
        assert_eq!(check(screen, &broken, false, Some(Codec::Jpeg)), None);
        let h264 = check(screen, &broken, false, Some(Codec::H264));
        assert!(h264.is_some(), "an H.264 frame is not looked into");
    }

    #[test]
    fn a_first_part_of_an_unknown_codec_is_refused() {
        let screen = Of::Screen(Video::default(), false);
        let mut writer = mp4::Writer::jpeg(320, 180);
        let stream = PICTURE.to_vec();
        writer.push(mp4::Sample { stream, at: 0 }).unwrap();
        let mut header = writer.take().remove(0);
        let entry = header.windows(4).position(|kind| kind == b"jpeg").unwrap();
        header[entry..entry + 4].copy_from_slice(b"png ");
        assert!(mp4::part_facts(&header, true).is_some());
        assert_eq!(check(screen, &header, true, None), None);
    }
}
