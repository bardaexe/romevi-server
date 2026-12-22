// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::SAMPLE_RATE;

/// A radio's numbers.
pub(crate) const RADIO: VoiceEffect = VoiceEffect {
    highpass: 350,
    lowpass: 3_000,
    drive: 35,
    noise: 8,
    squelch: 60,
    ..VoiceEffect::neutral(1)
};

/// `samples` of a sine of `hertz` at half of full scale.
pub(crate) fn sine(hertz: f64, samples: usize) -> Vec<f32> {
    let step = std::f64::consts::TAU * hertz / f64::from(SAMPLE_RATE);
    (0..samples)
        .map(|index| (0.5 * (step * index as f64).sin()) as f32)
        .collect()
}

/// How loud `samples` are (root mean square).
pub(crate) fn rms(samples: &[f32]) -> f64 {
    let sum: f64 = samples.iter().map(|s| f64::from(*s) * f64::from(*s)).sum();
    (sum / samples.len() as f64).sqrt()
}

const CLICKS: VoiceEffect = VoiceEffect {
    squelch: 100,
    ..VoiceEffect::neutral(2)
};

fn silence() -> [f32; FRAME_SAMPLES] {
    [0.0; FRAME_SAMPLES]
}

#[test]
fn a_table_keeps_the_good_entries_by_id() {
    let quiet = VoiceEffect {
        volume: 10,
        ..VoiceEffect::neutral(1)
    };
    let bad = VoiceEffect {
        drive: 101,
        ..VoiceEffect::neutral(3)
    };
    let table = Table::new(&VoiceEffects {
        effects: vec![RADIO, CLICKS, bad, quiet, VoiceEffect::neutral(NO_EFFECT)],
    });
    assert_eq!(table.count(), 2);
    assert_eq!(table.get(1), Some(&quiet));
    assert_eq!(table.get(2), Some(&CLICKS));
    for unknown in [NO_EFFECT, 3, MAX_EFFECTS, u8::MAX] {
        assert_eq!(table.get(unknown), None, "{unknown}");
    }
    // One past the most is not read.
    let mut effects = vec![RADIO; usize::from(MAX_EFFECTS)];
    effects.push(CLICKS);
    assert_eq!(Table::new(&VoiceEffects { effects }).get(2), None);
}

#[test]
fn a_tail_waits_for_the_stop_and_gives_the_chain_back() {
    let mut chains = Chains::new(1);
    let mut frame = silence();
    chains.speak(4, Some(&CLICKS), &mut frame);
    assert!(rms(&frame) > 0.0);
    assert!(chains.holds(4) && chains.any());
    // Every chain is taken: another voice stays as it is.
    let mut other = silence();
    chains.speak(5, Some(&CLICKS), &mut other);
    assert_eq!(other, silence());
    let nearly = STOPPED_AFTER - Duration::from_millis(1);
    assert!(chains.tail(4, nearly).is_none());
    assert!(chains.holds(4));
    let mut frames = 0;
    while chains.tail(4, STOPPED_AFTER).is_some() {
        frames += 1;
    }
    assert_eq!(frames, 4);
    assert!(!chains.any());
    chains.speak(5, Some(&CLICKS), &mut other);
    assert!(chains.holds(5));
    chains.release(5);
    assert!(chains.tail(5, STOPPED_AFTER).is_none());
}

#[test]
fn a_voice_that_turns_plain_ends_its_effect_over_the_plain_voice() {
    let mut chains = Chains::new(2);
    let mut frame = silence();
    chains.speak(4, None, &mut frame);
    assert!(!chains.any());
    chains.speak(4, Some(&CLICKS), &mut frame);
    // The burst, over three and a half frames of the plain voice.
    let mut last = silence();
    for number in 0..5 {
        last = silence();
        chains.speak(4, None, &mut last);
        assert_eq!(rms(&last) > 0.0, number < 4, "{number}");
    }
    assert_eq!(last, silence());
    assert!(!chains.any());
}

#[test]
fn a_chain_used_again_starts_clean() {
    let hall = VoiceEffect {
        reverb: 100,
        room: 100,
        ..VoiceEffect::neutral(3)
    };
    let mut chains = Chains::new(1);
    let mut loud = [1.0; FRAME_SAMPLES];
    chains.speak(4, Some(&hall), &mut loud);
    chains.release_all();
    // Longer than the longest delay of the room: an echo left behind would be heard.
    for _ in 0..3 {
        let mut frame = silence();
        chains.speak(5, Some(&hall), &mut frame);
        assert_eq!(frame, silence());
    }
}
