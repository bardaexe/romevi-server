// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 9044104:
// `mods/sixm/src/voice.rs` (the tests `a_talk_key_held_over_a_menu_has_to_be_pressed_again`,
// `speech_uses_only_recent_silence_and_hangs_for_twenty_frames`,
// `detecting_without_suppression_does_not_change_the_audio`,
// `gain_raises_dialogue_but_bounds_peaks_and_keeps_silence`,
// `suppression_reduces_background_before_mic_boost`,
// `receiver_levels_quiet_remote_voice_before_playback` and
// `receiver_does_not_amplify_hiss_or_inherit_gain_on_peaks`). Changed by the ROME VI
// contributors, 2026: 40 ms frames at 48 kHz (the hang is ten frames); instants built from one
// base; the playback stage in place of FasterMP's mixer; the frame budget checked against the
// server's rate instead of a budget of the game's own.

use std::time::{Duration, Instant};

use romevi_voice::{FRAME_MS, FRAME_SAMPLES};

use super::filter::CaptureFilter;
use super::gate::{HANG, Mode, PRE_ROLL_FRAMES, PRE_ROLL_FRESH, SPEECH, SpeechGate};
use super::level::{VoiceLevel, boosted};
use super::*;

/// One frame's length.
const FRAME: Duration = Duration::from_millis(FRAME_MS as u64);
/// How many frames the open microphone keeps sending after speech: `HANG` in frames.
const HANG_FRAMES: u64 = 10;
/// The most frames a second the server's relay takes from one speaker
/// (`romevi-server`'s `net/voice/relay.rs`, `MAX_PER_SECOND`).
const SERVER_FRAMES_PER_SECOND: usize = 30;

#[test]
fn a_talk_key_held_over_a_page_has_to_be_pressed_again() {
    let mut was = false;
    for (key, page, want) in [
        (true, false, false), // talking
        (true, true, true),   // a page takes the keyboard
        (true, false, true),  // it let go, the key still down, however long
        (true, false, true),
        (false, false, false), // let go
        (true, false, false),  // pressed again: talking
    ] {
        was = still_with_page(key, page, was);
        assert_eq!(was, want);
    }
}

#[test]
fn speech_uses_only_recent_silence_and_hangs_for_ten_frames() {
    assert_eq!(HANG, FRAME * HANG_FRAMES as u32);
    let open = Mode {
        open: true,
        push: false,
    };
    let mut gate = SpeechGate::default();
    let start = Instant::now();
    let mut times = Vec::new();
    let spoken = 10;
    for i in 0..=spoken + HANG_FRAMES + 1 {
        let t = start + FRAME * i as u32;
        let speech = if i == spoken { SPEECH } else { 0.05 };
        gate.feed(t, vec![0.5; FRAME_SAMPLES], speech, open, |at, _| {
            assert!(t.duration_since(at) <= PRE_ROLL_FRESH);
            times.push(at);
        });
        if i < spoken {
            assert!(times.is_empty());
        }
    }
    let first = spoken - PRE_ROLL_FRAMES as u64;
    let expected: Vec<Instant> = (first..=spoken + HANG_FRAMES)
        .map(|i| start + FRAME * i as u32)
        .collect();
    assert_eq!(times, expected);
    // The talk key sends at once; what was held back long ago is stale.
    let both = Mode {
        open: true,
        push: true,
    };
    gate.feed(
        start + Duration::from_secs(2),
        vec![0.0; FRAME_SAMPLES],
        0.0,
        both,
        |at, _| times.push(at),
    );
    assert_eq!(times.len(), expected.len() + 1);
}

#[test]
fn the_open_microphone_stays_within_the_servers_rate() {
    // A frame every 40 ms, and at most the held-back frames on top, in any one second.
    let per_second = (1000 / FRAME_MS) as usize;
    assert!(per_second + PRE_ROLL_FRAMES <= SERVER_FRAMES_PER_SECOND);
}

#[test]
fn detecting_without_suppression_does_not_change_the_audio() {
    let mut detected = vec![0.03; FRAME_SAMPLES];
    let mut plain = detected.clone();
    CaptureFilter::default().process(&mut detected, false, 100, true);
    CaptureFilter::default().process(&mut plain, false, 100, false);
    assert_eq!(detected, plain);
}

#[test]
fn gain_raises_dialogue_but_bounds_peaks_and_keeps_silence() {
    assert!((boosted(0.05, 250) - 0.125).abs() < 0.0001);
    assert_eq!(boosted(0.0, 400), 0.0);
    assert_eq!(boosted(0.7, 0), 0.0);
    assert!(boosted(1.0, 400) < 0.98);
    assert!(boosted(-1.0, 400) > -0.98);
    assert!(boosted(0.9, 400) > boosted(0.8, 400));
    assert_eq!(boosted(f32::NAN, 100), 0.0);
}

#[test]
fn suppression_reduces_background_before_mic_boost() {
    let mut seed = 12345_u32;
    let mut total_clean = 0.0_f32;
    let mut total_raw = 0.0_f32;
    let (mut denoise, mut bypass) = (CaptureFilter::default(), CaptureFilter::default());
    // Three seconds of noise; the first second lets the model settle.
    let frames = 75;
    let settled = 25;
    for frame_no in 0..frames {
        let noise: Vec<f32> = (0..FRAME_SAMPLES)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed as f32 / u32::MAX as f32 - 0.5) * 0.025
            })
            .collect();
        let (mut clean, mut raw) = (noise.clone(), noise);
        denoise.process(&mut clean, true, 150, true);
        bypass.process(&mut raw, false, 150, true);
        assert!(clean.iter().all(|x| x.is_finite()));
        if frame_no >= settled {
            total_clean += clean.iter().map(|x| x * x).sum::<f32>();
            total_raw += raw.iter().map(|x| x * x).sum::<f32>();
        }
    }
    // At least 5 dB of suppression, without aiming for silent gaps.
    assert!(
        total_clean < total_raw * 0.316,
        "{total_clean} vs {total_raw}"
    );
}

#[test]
fn receiver_levels_quiet_remote_voice_before_playback() {
    let mut playback = Playback::default();
    for _ in 0..10 {
        let mut quiet = vec![0.007; FRAME_SAMPLES];
        playback.speaker(1, &mut quiet);
    }
    let mut quiet = vec![0.007; FRAME_SAMPLES];
    playback.speaker(1, &mut quiet);
    assert!(quiet[FRAME_SAMPLES - 1] > 0.065);
    let quiet_gain = playback.levels[&1].gain;
    let mut loud = vec![0.65; FRAME_SAMPLES];
    playback.speaker(2, &mut loud);
    assert_eq!(playback.levels[&1].gain, quiet_gain);
    assert_eq!(playback.levels[&2].gain, 1.0);
    playback.forget(1);
    assert!(!playback.levels.contains_key(&1));
}

#[test]
fn receiver_does_not_amplify_hiss_or_inherit_gain_on_peaks() {
    let mut level = VoiceLevel { gain: 16.0 };
    let mut silence = vec![0.0; FRAME_SAMPLES];
    level.frame(&mut silence);
    assert!(silence.iter().all(|x| *x == 0.0));
    let mut noise = vec![0.0005; FRAME_SAMPLES];
    level.frame(&mut noise);
    assert!(noise.iter().all(|x| *x == 0.0005));
    let mut loud = vec![0.7; FRAME_SAMPLES];
    level.frame(&mut loud);
    assert!(loud.iter().all(|x| *x == 0.7));
    let mut stereo = vec![0.7, -1.0];
    Playback::default().output(&mut stereo, 200);
    assert!(stereo.iter().all(|x| x.abs() < 0.98));
}
