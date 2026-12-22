// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The filters of a voice effect: a high-pass and a low-pass of 24 dB an octave, each two
//! second-order sections in a row (a fourth-order Butterworth response).
use std::f64::consts::TAU;

use romevi_session::voice_effect::FILTER_OFF;

use crate::SAMPLE_RATE;

/// The sharpness (Q) of the two sections that together make a fourth-order Butterworth filter:
/// 1 / (2 cos(π/8)) and 1 / (2 cos(3π/8)).
const BUTTERWORTH_Q: [f64; 2] = [0.541_196_100_146_197, 1.306_562_964_876_377];
/// A remembered value smaller than this is silence: left to shrink on, it would reach numbers a
/// processor is slow with.
const SILENCE: f64 = 1e-20;

/// One section's coefficients, normalised (a0 is 1). In `f64`: a corner at 20 Hz is too fine
/// for `f32` at 48,000 samples a second.
#[derive(Clone, Copy, Debug, Default)]
struct Coefficients {
    b: [f64; 3],
    a: [f64; 2],
}

/// Which side of its corner a filter lets through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pass {
    /// What is above the corner.
    High,
    /// What is below it.
    Low,
}

impl Coefficients {
    /// A section with its corner at `hertz` and sharpness `q` (the bilinear transform of the
    /// analogue second-order filter).
    fn new(pass: Pass, hertz: f64, q: f64) -> Self {
        let omega = TAU * hertz / f64::from(SAMPLE_RATE);
        let (sin, cos) = omega.sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha;
        let b = match pass {
            Pass::High => [(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0],
            Pass::Low => [(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0],
        };
        Self {
            b: b.map(|value| value / a0),
            a: [-2.0 * cos / a0, (1.0 - alpha) / a0],
        }
    }
}

/// One filter and what it remembers of the samples before.
#[derive(Debug)]
pub(super) struct Filter {
    pass: Pass,
    /// None: off, and samples go through as they are.
    sections: Option<[Coefficients; 2]>,
    memory: [[f64; 2]; 2],
}

impl Filter {
    /// A filter that is off.
    pub(super) fn new(pass: Pass) -> Self {
        Self {
            pass,
            sections: None,
            memory: [[0.0; 2]; 2],
        }
    }

    /// The corner is at `hertz` from the next sample on ([`FILTER_OFF`]: none). What it
    /// remembers stays, so a change in the middle of a voice does not click.
    pub(super) fn set(&mut self, hertz: u16) {
        if hertz == FILTER_OFF {
            self.sections = None;
            self.clear();
        } else {
            let corner = f64::from(hertz);
            self.sections = Some(BUTTERWORTH_Q.map(|q| Coefficients::new(self.pass, corner, q)));
        }
    }

    /// Forgets the samples before.
    pub(super) fn clear(&mut self) {
        self.memory = [[0.0; 2]; 2];
    }

    /// The next sample, filtered (each section in transposed direct form II).
    pub(super) fn run(&mut self, sample: f64) -> f64 {
        let Some(sections) = &self.sections else {
            return sample;
        };
        let mut value = sample;
        for (section, memory) in sections.iter().zip(&mut self.memory) {
            let out = section.b[0] * value + memory[0];
            memory[0] = section.b[1] * value - section.a[0] * out + memory[1];
            memory[1] = section.b[2] * value - section.a[1] * out;
            value = out;
        }
        value
    }

    /// After a frame: what is next to nothing becomes nothing.
    pub(super) fn settle(&mut self) {
        for value in self.memory.iter_mut().flatten() {
            if value.abs() < SILENCE {
                *value = 0.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::tests::{rms, sine};

    /// Samples left out of a measure while the filter settles: a fifth of a second.
    const SETTLING: usize = SAMPLE_RATE as usize / 5;

    fn filter(pass: Pass, hertz: u16) -> Filter {
        let mut filter = Filter::new(pass);
        filter.set(hertz);
        filter
    }

    /// How much louder (or quieter) a sine of `hertz` comes out, in decibels.
    fn gain(pass: Pass, corner: u16, hertz: f64) -> f64 {
        let mut filter = filter(pass, corner);
        let sine = sine(hertz, SAMPLE_RATE as usize);
        let out: Vec<f32> = sine
            .iter()
            .map(|sample| filter.run(f64::from(*sample)) as f32)
            .collect();
        20.0 * (rms(&out[SETTLING..]) / rms(&sine[SETTLING..])).log10()
    }

    #[test]
    fn each_filter_keeps_its_side_and_cuts_the_other() {
        assert!(gain(Pass::High, 300, 60.0) < -40.0);
        assert!(gain(Pass::High, 300, 1_000.0).abs() < 1.0);
        assert!(gain(Pass::Low, 800, 4_000.0) < -40.0);
        assert!(gain(Pass::Low, 800, 200.0).abs() < 1.0);
        // At the corner a Butterworth filter is 3 dB down.
        assert!((gain(Pass::High, 1_000, 1_000.0) + 3.0).abs() < 0.2);
        assert!((gain(Pass::Low, 1_000, 1_000.0) + 3.0).abs() < 0.2);
    }

    #[test]
    fn the_extreme_corners_stay_stable() {
        for (pass, corners) in [(Pass::High, [20, 8_000]), (Pass::Low, [100, 20_000])] {
            for corner in corners {
                let mut filter = filter(pass, corner);
                let loudest = (0..10 * SAMPLE_RATE)
                    .map(|index| filter.run(if index % 97 < 48 { 1.0 } else { -1.0 }).abs())
                    .fold(0.0, f64::max);
                assert!(loudest < 3.0, "{pass:?} {corner}: {loudest}");
            }
        }
    }

    #[test]
    fn off_changes_nothing_and_silence_settles_to_nothing() {
        let mut off = Filter::new(Pass::Low);
        assert_eq!(off.run(0.3), 0.3);
        let mut on = filter(Pass::High, 8_000);
        on.run(1.0);
        for _ in 0..SAMPLE_RATE {
            on.run(0.0);
        }
        on.settle();
        assert_eq!(on.memory, [[0.0; 2]; 2]);
    }
}
