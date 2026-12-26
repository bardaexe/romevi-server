// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether a part from a game is what its kind of recording writes, and how far into the
//! recording it reaches: whole Ogg pages for a voice recording (`romevi_session::record`),
//! whole MP4 boxes for a screen recording (`romevi_session::mp4`).

use super::Of;
use romevi_session::{mp4, record, screen};

/// Samples a second of a voice recording (Opus, RFC 7845).
const OPUS_RATE: f64 = 48_000.0;

/// What a part of a recording of `of` is: none when it is not what a game writes; else how far
/// it reaches (Opus samples, or ticks of a screen recording), when it says. `first` is whether
/// nothing of the recording was kept before it.
pub(super) fn check(of: Of, bytes: &[u8], first: bool) -> Option<Option<u64>> {
    match of {
        Of::Voice => record::ogg_pages(bytes).then(|| record::ogg_last_granule(bytes)),
        Of::Screen(..) => mp4::part_facts(bytes, first).map(|facts| facts.end),
    }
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

    #[test]
    fn each_kind_takes_only_its_own_parts() {
        let screen = Of::Screen(Video::default(), false);
        let mut writer = mp4::Writer::new(320, 180);
        let key = vec![
            0, 0, 1, 0x67, 66, 0, 30, 1, 0, 0, 1, 0x68, 0xCE, 0, 0, 1, 0x65, 9,
        ];
        writer.push(mp4::Sample { stream: key, at: 0 }).unwrap();
        let parts = writer.finish(9000);
        assert_eq!(check(screen, &parts[0], true), Some(None));
        assert_eq!(check(screen, &parts[1], false), Some(Some(9000)));
        assert_eq!(check(screen, &parts[1], true), None, "the header first");
        assert_eq!(check(Of::Voice, &parts[1], false), None);
        assert_eq!(seconds(screen, 45_000), 0.5);
        assert_eq!(seconds(Of::Voice, 24_000), 0.5);
    }
}
