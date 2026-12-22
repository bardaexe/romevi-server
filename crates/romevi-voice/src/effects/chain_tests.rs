// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::{
    FRAME_SAMPLES, SAMPLE_RATE,
    effects::tests::{RADIO, rms, sine},
};

const SPEAKER: u64 = 5;

fn chain() -> Chain {
    let mut chain = Chain::new();
    chain.begin(SPEAKER);
    chain
}

fn plain() -> VoiceEffect {
    VoiceEffect::neutral(1)
}

/// `voice` through `effect`, frame by frame.
fn spoken(chain: &mut Chain, effect: &VoiceEffect, voice: &[f32]) -> Vec<f32> {
    let mut out = voice.to_vec();
    for frame in out.chunks_mut(FRAME_SAMPLES) {
        chain.speak(effect, frame);
    }
    out
}

/// How many frames of tail are left once the voice stopped.
fn tails(chain: &mut Chain) -> usize {
    let mut frame = [0.0; FRAME_SAMPLES];
    (0..).take_while(|_| chain.tail(true, &mut frame)).count()
}

#[test]
fn a_neutral_effect_changes_no_sample_and_leaves_no_tail() {
    let voice = sine(440.0, FRAME_SAMPLES * 3);
    let mut chain = chain();
    assert_eq!(spoken(&mut chain, &plain(), &voice), voice);
    assert!(!chain.is_idle());
    assert_eq!(tails(&mut chain), 0);
    assert!(chain.is_idle());
}

#[test]
fn frames_join_as_one_voice() {
    let voice = sine(440.0, FRAME_SAMPLES * 4);
    let effect = VoiceEffect {
        reverb: 40,
        ..RADIO
    };
    let framed = spoken(&mut chain(), &effect, &voice);
    let mut whole = voice;
    chain().speak(&effect, &mut whole);
    let apart = framed
        .iter()
        .zip(&whole)
        .map(|(one, other)| (one - other).abs())
        .fold(0.0, f32::max);
    assert!(apart < 1e-6, "{apart}");
}

#[test]
fn squelch_opens_with_a_click_and_closes_with_a_burst() {
    let effect = VoiceEffect {
        squelch: 100,
        ..plain()
    };
    let silence = [0.0; FRAME_SAMPLES];
    let mut chain = chain();
    let opening = spoken(&mut chain, &effect, &silence);
    // The first 10 ms, then what comes after the click's 30 ms.
    assert!(rms(&opening[..480]) > 0.05);
    assert_eq!(rms(&opening[1_440..]), 0.0);
    assert_eq!(rms(&spoken(&mut chain, &effect, &silence)), 0.0);

    // Not known to have stopped: no burst yet.
    let mut frame = [0.0; FRAME_SAMPLES];
    assert!(!chain.tail(false, &mut frame));
    assert!(!chain.is_idle());
    // 140 ms are three and a half frames.
    assert!(chain.tail(true, &mut frame));
    assert!(rms(&frame) > 0.1);
    assert_eq!(tails(&mut chain), 3);
    assert!(chain.is_idle());
    // The next word opens again.
    assert!(rms(&spoken(&mut chain, &effect, &silence)) > 0.0);
}

#[test]
fn a_room_rings_before_the_voice_is_known_to_have_stopped() {
    let hall = VoiceEffect {
        reverb: 50,
        room: 0,
        ..plain()
    };
    let mut chain = chain();
    spoken(&mut chain, &hall, &sine(440.0, FRAME_SAMPLES * 4));
    let mut frame = [0.0; FRAME_SAMPLES];
    assert!(chain.tail(false, &mut frame));
    assert!(rms(&frame) > 0.0);
    // The smallest room rings 0.3 s: seven and a half frames, one of them played.
    assert_eq!(tails(&mut chain), 7);
}

/// Effects at the ends of what every number may be.
fn extremes() -> [VoiceEffect; 4] {
    [
        VoiceEffect {
            highpass: 20,
            lowpass: 20_000,
            drive: 100,
            noise: 100,
            squelch: 100,
            reverb: 100,
            room: 100,
            volume: 200,
            ..plain()
        },
        VoiceEffect {
            highpass: 7_999,
            lowpass: 8_000,
            reverb: 100,
            volume: 200,
            ..plain()
        },
        VoiceEffect {
            lowpass: 100,
            drive: 1,
            volume: 0,
            ..plain()
        },
        RADIO,
    ]
}

#[test]
fn any_input_through_the_extremes_stays_bounded() {
    let mut noise = Noise::new(9);
    let mut chain = chain();
    let mut frame = [0.0; FRAME_SAMPLES];
    let within = |frame: &[f32]| frame.iter().all(|s| f64::from(s.abs()) <= LOUDEST);
    let frames = 10 * SAMPLE_RATE as usize / FRAME_SAMPLES;
    // Ten seconds of full-scale noise, the effect changing with each frame.
    for effect in extremes().iter().cycle().take(frames) {
        frame.fill_with(|| noise.sample() as f32);
        frame[..4].copy_from_slice(&[f32::NAN, f32::INFINITY, f32::MAX, f32::MIN]);
        chain.speak(effect, &mut frame);
        assert!(within(&frame), "{effect:?}");
    }
    while chain.tail(true, &mut frame) {
        assert!(within(&frame));
    }
}

#[test]
fn a_radio_is_thin_and_an_effect_s_volume_scales_it() {
    let through = |effect: &VoiceEffect, hertz: f64| {
        let out = spoken(&mut chain(), effect, &sine(hertz, SAMPLE_RATE as usize));
        rms(&out[SAMPLE_RATE as usize / 2..])
    };
    assert!(through(&RADIO, 1_000.0) > 10.0 * through(&RADIO, 60.0));
    let half = VoiceEffect {
        volume: 50,
        ..plain()
    };
    let ratio = through(&half, 440.0) / through(&plain(), 440.0);
    assert!((ratio - 0.5).abs() < 1e-3, "{ratio}");
}
