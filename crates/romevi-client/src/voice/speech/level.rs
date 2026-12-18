// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 9044104:
// `mods/sixm/src/voice.rs` (`boosted`; `VoiceLevel` with its `Default` and `frame`). Changed by
// the ROME VI contributors, 2026: frames of any length instead of 320-sample arrays; the
// numbers named; the gain's step per 40 ms frame instead of per 20 ms; the volume in `u16`
// percent.

//! Loudness: a gain whose peaks roll off instead of clipping ([`boosted`]), and quiet speech
//! levelled up towards a steady loudness ([`VoiceLevel`]).

/// Below this magnitude a sample is scaled as it is; above it, peaks roll off.
const KNEE: f32 = 0.65;
/// How far above the knee a peak may still rise: no sample goes past `KNEE + ROLL_OFF` (0.98).
const ROLL_OFF: f32 = 0.33;
/// The most of a peak's excess over the knee that is counted (keeps the curve finite).
const MAX_EXCESS: f32 = 100.0;
/// One percent, as a factor.
const ONE_PERCENT: f32 = 0.01;

/// `sample` at `percent` of its volume: quiet speech scaled linearly, peaks rolled off below
/// full scale instead of clipped. A sample that is not a number is silence.
pub(crate) fn boosted(sample: f32, percent: u16) -> f32 {
    if !sample.is_finite() {
        return 0.0;
    }
    let scaled = sample * (f32::from(percent) * ONE_PERCENT);
    let magnitude = scaled.abs();
    if magnitude <= KNEE {
        return scaled;
    }
    let excess = (magnitude - KNEE).min(MAX_EXCESS);
    scaled.signum() * (KNEE + ROLL_OFF * excess / (ROLL_OFF + excess))
}

/// The loudness (root mean square) quiet speech is raised towards.
const TARGET: f32 = 0.11;
/// The most a frame is raised.
const MAX_GAIN: f32 = 16.0;
/// A frame quieter than this (root mean square) is silence or hiss: never raised.
const SILENCE_RMS: f32 = 0.0015;
/// A frame whose peak is below this is never raised either.
const SILENCE_PEAK: f32 = 0.003;
/// The highest a raised frame's peak may go.
const PEAK_CEILING: f32 = 0.64;
/// The share of the way to the wanted gain taken in 20 ms.
const STEP_PER_20_MS: f32 = 0.27;
/// The same pace for one 40 ms frame: two 20 ms steps.
const STEP: f32 = 1.0 - (1.0 - STEP_PER_20_MS) * (1.0 - STEP_PER_20_MS);

/// Upward levelling of one voice: quiet speech is raised gradually, strong speech keeps its
/// dynamics, and silence and hiss are left alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct VoiceLevel {
    pub(crate) gain: f32,
}

impl Default for VoiceLevel {
    fn default() -> Self {
        Self { gain: 1.0 }
    }
}

impl VoiceLevel {
    /// Levels one frame in place.
    pub(crate) fn frame(&mut self, pcm: &mut [f32]) {
        if pcm.is_empty() {
            return;
        }
        let count = pcm.len() as f32;
        let (energy, peak) = pcm.iter().fold((0.0_f32, 0.0_f32), |(energy, peak), &x| {
            (energy + x * x, peak.max(x.abs()))
        });
        let rms = (energy / count).sqrt();
        // Do not boost digital silence or background hiss below the threshold.
        if rms < SILENCE_RMS || peak < SILENCE_PEAK {
            return;
        }
        // Upward levelling only: already strong material keeps its dynamics. The first sample
        // of a loud frame must not inherit a quiet frame's boost.
        let ceiling = (PEAK_CEILING / peak).clamp(1.0, MAX_GAIN);
        let wanted = (TARGET / rms).clamp(1.0, ceiling);
        let from = self.gain.min(wanted);
        self.gain = from + (wanted - from) * STEP;
        for (i, x) in pcm.iter_mut().enumerate() {
            *x *= from + (self.gain - from) * ((i + 1) as f32 / count);
        }
    }
}
