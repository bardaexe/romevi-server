// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The title's sound as the recording hears it: its channels (a bed of up to 7.1.4 speakers and more,
//! a mono buffer each) made two.

use windows::Win32::Media::Audio::{
    AudioObjectType, AudioObjectType_BackCenter, AudioObjectType_BackLeft,
    AudioObjectType_BackRight, AudioObjectType_BottomBackLeft, AudioObjectType_BottomBackRight,
    AudioObjectType_BottomFrontLeft, AudioObjectType_BottomFrontRight, AudioObjectType_FrontCenter,
    AudioObjectType_FrontLeft, AudioObjectType_FrontRight, AudioObjectType_SideLeft,
    AudioObjectType_SideRight, AudioObjectType_TopBackLeft, AudioObjectType_TopBackRight,
    AudioObjectType_TopFrontLeft, AudioObjectType_TopFrontRight,
};

/// −3 dB: the centre in both sides, and the speakers beside and behind in theirs (ITU-R BS.775).
const HALF_POWER: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// −6 dB: the speakers farther up, down and behind.
const FAR: f32 = 0.5;

/// How much of the speaker `kind` goes left and right: none for the low one, which two speakers
/// leave out, and for what is no speaker.
#[expect(non_upper_case_globals, reason = "Windows' names, matched on")]
pub(super) fn sides(kind: AudioObjectType) -> Option<[f32; 2]> {
    let (left, right) = ([1.0, 0.0], [0.0, 1.0]);
    let scaled = |[left, right]: [f32; 2], by: f32| [left * by, right * by];
    Some(match kind {
        AudioObjectType_FrontLeft => left,
        AudioObjectType_FrontRight => right,
        AudioObjectType_FrontCenter => [HALF_POWER; 2],
        AudioObjectType_BackCenter => [FAR; 2],
        AudioObjectType_SideLeft | AudioObjectType_BackLeft | AudioObjectType_TopFrontLeft => {
            scaled(left, HALF_POWER)
        }
        AudioObjectType_SideRight | AudioObjectType_BackRight | AudioObjectType_TopFrontRight => {
            scaled(right, HALF_POWER)
        }
        AudioObjectType_TopBackLeft
        | AudioObjectType_BottomFrontLeft
        | AudioObjectType_BottomBackLeft => scaled(left, FAR),
        AudioObjectType_TopBackRight
        | AudioObjectType_BottomFrontRight
        | AudioObjectType_BottomBackRight => scaled(right, FAR),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Media::Audio::{AudioObjectType_Dynamic, AudioObjectType_LowFrequency};

    #[test]
    fn every_speaker_but_the_low_one_is_heard_and_both_sides_alike() {
        // The speakers are the bits 1 to 17 (`spatialaudioclient.h`).
        let speakers = (1..=17).map(|bit| AudioObjectType(1 << bit));
        let heard: Vec<_> = speakers.filter_map(sides).collect();
        assert_eq!(heard.len(), 16);
        let sum = |side: usize| heard.iter().map(|sides| sides[side]).sum::<f32>();
        assert!((sum(0) - sum(1)).abs() < 1e-6);
        assert_eq!(sides(AudioObjectType_LowFrequency), None);
        assert_eq!(sides(AudioObjectType_Dynamic), None);
    }
}
