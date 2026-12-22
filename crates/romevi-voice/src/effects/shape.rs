// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The parts of a voice effect that need no memory of the voice: soft clipping, static, and how
//! loud the click at a voice's start and the burst at its end are.
use romevi_session::voice_effect::MAX_AMOUNT;

use crate::SAMPLE_RATE;

/// Samples in a millisecond.
const PER_MS: usize = SAMPLE_RATE as usize / 1_000;
/// How much a voice is turned up into the clipping at full drive.
const DRIVE_MAX_GAIN: f64 = 24.0;
/// How loud the static is at full noise, of full scale.
const NOISE_FULL: f64 = 0.15;
/// How loud the click and the burst are at full squelch, of full scale.
const SQUELCH_FULL: f64 = 0.35;
/// How long the click at a voice's start fades out, in samples: 30 ms.
const OPEN_CLICK: usize = 30 * PER_MS;
/// How long the burst after a voice's end is, in samples: 140 ms.
pub(super) const CLOSE_BURST: usize = 140 * PER_MS;
/// How long the burst's end fades out, in samples: 40 ms.
const CLOSE_RAMP: usize = 40 * PER_MS;

/// An amount of 0 to 100 as a share of the whole.
pub(super) fn share(amount: u8) -> f64 {
    f64::from(amount) / f64::from(MAX_AMOUNT)
}

/// Soft clipping: quiet speech comes up, peaks flatten, full scale stays full scale.
#[derive(Clone, Copy, Debug)]
pub(super) struct Drive {
    gain: f64,
    /// Brings full scale back to full scale.
    scale: f64,
}

impl Drive {
    /// None: off.
    pub(super) fn new(amount: u8) -> Option<Self> {
        (amount > 0).then(|| {
            let gain = 1.0 + (DRIVE_MAX_GAIN - 1.0) * share(amount);
            Self {
                gain,
                scale: 1.0 / gain.tanh(),
            }
        })
    }

    pub(super) fn run(self, sample: f64) -> f64 {
        (self.gain * sample).tanh() * self.scale
    }
}

/// White noise from a 32-bit xorshift generator: the same seed gives the same noise.
#[derive(Clone, Copy, Debug)]
pub(super) struct Noise(u32);

impl Noise {
    /// The seed used when a speaker's id gives 0, which the generator would never leave.
    const FALLBACK_SEED: u32 = 0x9E37_79B9;

    pub(super) fn new(speaker: u64) -> Self {
        let folded = (speaker ^ (speaker >> 32)) as u32;
        Self(if folded == 0 {
            Self::FALLBACK_SEED
        } else {
            folded
        })
    }

    /// The next sample, from −1 to 1.
    pub(super) fn sample(&mut self) -> f64 {
        // The three shifts of the 32-bit generator G. Marsaglia published.
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        f64::from(self.0) / f64::from(u32::MAX) * 2.0 - 1.0
    }
}

/// How loud the static under a voice is, of full scale.
pub(super) fn static_level(noise: u8) -> f64 {
    NOISE_FULL * share(noise)
}

/// How loud the click is `sample` samples after a voice started, of full scale.
pub(super) fn click_level(squelch: u8, sample: usize) -> f64 {
    if squelch == 0 || sample >= OPEN_CLICK {
        return 0.0;
    }
    SQUELCH_FULL * share(squelch) * (1.0 - sample as f64 / OPEN_CLICK as f64)
}

/// How loud the closing burst is `sample` samples after it started, of full scale: even, then
/// fading out at its end.
pub(super) fn burst_level(squelch: u8, sample: usize) -> f64 {
    let left = CLOSE_BURST.saturating_sub(sample);
    SQUELCH_FULL * share(squelch) * (left as f64 / CLOSE_RAMP as f64).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::tests::{rms, sine};

    #[test]
    fn drive_presses_without_passing_full_scale() {
        assert!(Drive::new(0).is_none());
        for amount in [1, 35, MAX_AMOUNT] {
            let drive = Drive::new(amount).unwrap();
            assert!((drive.run(1.0) - 1.0).abs() < 1e-9);
            let mut before = -1.0 - 1e-9;
            for step in -100..=100 {
                let sample = f64::from(step) / 100.0;
                let out = drive.run(sample);
                assert!(out >= before && out.abs() <= 1.0 + 1e-9, "{amount} {step}");
                assert!((out + drive.run(-sample)).abs() < 1e-12);
                before = out;
            }
        }
        let quiet: Vec<f32> = sine(400.0, 4_800).iter().map(|s| s * 0.1).collect();
        let drive = Drive::new(50).unwrap();
        let pressed: Vec<f32> = quiet
            .iter()
            .map(|sample| drive.run(f64::from(*sample)) as f32)
            .collect();
        assert!(rms(&pressed) > 2.0 * rms(&quiet));
    }

    #[test]
    fn noise_repeats_from_its_seed_and_is_even() {
        let take = |speaker| -> Vec<f32> {
            let mut noise = Noise::new(speaker);
            (0..SAMPLE_RATE).map(|_| noise.sample() as f32).collect()
        };
        let one = take(7);
        assert_eq!(one, take(7));
        assert_ne!(one, take(8));
        assert!(one.iter().all(|sample| sample.abs() <= 1.0));
        let mean = one.iter().map(|s| f64::from(*s)).sum::<f64>() / one.len() as f64;
        assert!(mean.abs() < 0.02, "{mean}");
        // Even noise from −1 to 1 has an RMS of 1/√3.
        assert!((rms(&one) - 3f64.sqrt().recip()).abs() < 0.02);
        // A speaker whose id folds to 0 has noise too.
        assert!(rms(&take(0)) > 0.5);
    }

    #[test]
    fn the_levels_follow_their_amounts_and_end() {
        assert_eq!(static_level(0), 0.0);
        assert!((static_level(100) - 2.0 * static_level(50)).abs() < 1e-12);
        assert_eq!(click_level(0, 0), 0.0);
        assert_eq!(click_level(100, 0), SQUELCH_FULL);
        assert!(click_level(100, OPEN_CLICK - 1) > 0.0);
        assert_eq!(click_level(100, OPEN_CLICK), 0.0);
        assert_eq!(burst_level(100, 0), SQUELCH_FULL);
        assert_eq!(burst_level(100, CLOSE_BURST - CLOSE_RAMP), SQUELCH_FULL);
        assert!(burst_level(100, CLOSE_BURST - 1) < 0.01);
        assert_eq!(burst_level(100, CLOSE_BURST), 0.0);
    }
}
