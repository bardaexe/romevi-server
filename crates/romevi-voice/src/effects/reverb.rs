// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The echo of a room: four comb filters side by side (the ringing), each darkening as it
//! rings, into two all-pass filters in a row (which blur the ringing into an even tail). The
//! lines are set aside once, when the reverb is made, and never grow.
use super::shape::share;
use crate::SAMPLE_RATE;

/// The combs' delays in samples (35 to 47 ms), without common factors so their echoes do not
/// fall together.
const COMB_DELAYS: [usize; 4] = [1_687, 1_931, 2_053, 2_251];
/// The all-passes' delays in samples.
const PASS_DELAYS: [usize; 2] = [347, 113];
/// How much an all-pass feeds back.
const PASS_FEEDBACK: f32 = 0.7;
/// How much of the last echo stays in the next one: the higher, the darker the ringing.
const DAMPING: f32 = 0.25;
/// How long the smallest room rings, in seconds, until it is a thousandth as loud (−60 dB).
const SHORTEST_RING: f64 = 0.3;
/// How much longer the largest room rings, in seconds.
const RING_SPAN: f64 = 2.2;
/// How much of the echo is mixed in at full reverb.
const WET_MAX: f64 = 0.6;
/// Each comb's share: the four echoes differ, so together they are as loud as the voice.
const COMB_SHARE: f64 = 0.5;
/// A remembered sample smaller than this is silence: left to shrink on, it would reach numbers
/// a processor is slow with.
const SILENCE: f32 = 1e-20;

fn settled(sample: f32) -> f32 {
    if sample.abs() < SILENCE { 0.0 } else { sample }
}

/// A line of the samples before, read and written round and round.
#[derive(Debug)]
struct Line {
    samples: Box<[f32]>,
    at: usize,
}

impl Line {
    fn new(delay: usize) -> Self {
        Self {
            samples: vec![0.0; delay].into_boxed_slice(),
            at: 0,
        }
    }

    /// The oldest sample.
    fn oldest(&self) -> f32 {
        self.samples[self.at]
    }

    /// Puts `sample` in place of the oldest.
    fn push(&mut self, sample: f32) {
        self.samples[self.at] = settled(sample);
        self.at = (self.at + 1) % self.samples.len();
    }
}

#[derive(Debug)]
struct Comb {
    line: Line,
    /// How much of each echo comes back as the next.
    feedback: f32,
    /// How much of the voice goes in, so that a long ring is as loud as a short one.
    input: f32,
    /// The last echo, darkened.
    damped: f32,
}

impl Comb {
    fn run(&mut self, sample: f32) -> f32 {
        let echo = self.line.oldest();
        self.damped = settled(echo * (1.0 - DAMPING) + self.damped * DAMPING);
        self.line
            .push(sample * self.input + self.damped * self.feedback);
        echo
    }
}

/// One speaker's room.
#[derive(Debug)]
pub(super) struct Reverb {
    combs: [Comb; 4],
    passes: [Line; 2],
    /// How much of the echo is mixed in.
    wet: f32,
    /// Whether the voice goes in. Off, what already rings rings out.
    on: bool,
    /// How long the room rings, in samples.
    ring: usize,
    /// How many samples it still rings.
    left: usize,
}

impl Reverb {
    /// A room that is off, its lines set aside.
    pub(super) fn new() -> Self {
        Self {
            combs: COMB_DELAYS.map(|delay| Comb {
                line: Line::new(delay),
                feedback: 0.0,
                input: 0.0,
                damped: 0.0,
            }),
            passes: PASS_DELAYS.map(Line::new),
            wet: 0.0,
            on: false,
            ring: 0,
            left: 0,
        }
    }

    /// `reverb` of the echo of a room of size `room` from the next sample on (each 0 to 100).
    /// Without any, what rings already rings out as it was.
    pub(super) fn set(&mut self, reverb: u8, room: u8) {
        self.on = reverb > 0;
        if !self.on {
            return;
        }
        let samples = (SHORTEST_RING + RING_SPAN * share(room)) * f64::from(SAMPLE_RATE);
        self.wet = (WET_MAX * share(reverb)) as f32;
        self.ring = samples as usize;
        for (comb, delay) in self.combs.iter_mut().zip(COMB_DELAYS) {
            // Down by 60 dB (a factor of 10⁻³) after the ring's length.
            let feedback = 10f64.powf(-3.0 * delay as f64 / samples);
            comb.feedback = feedback as f32;
            comb.input = (COMB_SHARE * (1.0 - feedback * feedback).sqrt()) as f32;
        }
    }

    /// Whether anything still rings.
    pub(super) fn ringing(&self) -> bool {
        self.left > 0
    }

    /// The echo to add to `sample`. The sample goes in when it is `voiced` and the room is on;
    /// otherwise what rings goes on ringing until it is silent.
    pub(super) fn run(&mut self, sample: f64, voiced: bool) -> f64 {
        let input = if voiced && self.on {
            self.left = self.ring;
            sample as f32
        } else if self.left > 0 {
            self.left -= 1;
            0.0
        } else {
            return 0.0;
        };
        let mut echo: f32 = self.combs.iter_mut().map(|comb| comb.run(input)).sum();
        for line in &mut self.passes {
            let oldest = line.oldest();
            let stored = echo + oldest * PASS_FEEDBACK;
            line.push(stored);
            echo = oldest - stored * PASS_FEEDBACK;
        }
        if self.left == 0 {
            self.clear();
        }
        f64::from(echo * self.wet)
    }

    /// Silences the room at once.
    pub(super) fn clear(&mut self) {
        self.left = 0;
        for comb in &mut self.combs {
            comb.line.samples.fill(0.0);
            comb.damped = 0.0;
        }
        for line in &mut self.passes {
            line.samples.fill(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FRAME_SAMPLES, effects::tests::rms};

    /// The most frames any room rings on for.
    const MOST_FRAMES: usize =
        ((SHORTEST_RING + RING_SPAN) * SAMPLE_RATE as f64) as usize / FRAME_SAMPLES + 1;

    /// How loud each frame after one impulse is, until the room is silent.
    fn ring(room: u8) -> Vec<f64> {
        let mut reverb = Reverb::new();
        reverb.set(100, room);
        reverb.run(1.0, true);
        let mut frames = Vec::new();
        while reverb.ringing() {
            let frame: Vec<f32> = (0..FRAME_SAMPLES)
                .map(|_| reverb.run(0.0, false) as f32)
                .collect();
            frames.push(rms(&frame));
            assert!(frames.len() <= MOST_FRAMES);
        }
        frames
    }

    #[test]
    fn an_impulse_rings_and_dies_away() {
        let frames = ring(50);
        // The first echo comes after the shortest comb's delay, within the first frame.
        assert!(frames[0] > 0.0);
        let mut before = f64::MAX;
        for part in frames.chunks_exact(frames.len() / 4) {
            let loudness: f64 = part.iter().sum();
            assert!(loudness < before);
            before = loudness;
        }
        assert!(*frames.last().unwrap() < frames[1] / 100.0);
        assert!(ring(100).len() > 2 * ring(0).len());
    }

    #[test]
    fn a_room_that_is_off_is_silent_and_one_turned_off_rings_out() {
        let mut reverb = Reverb::new();
        reverb.set(0, 50);
        assert_eq!(reverb.run(1.0, true), 0.0);
        assert!(!reverb.ringing());
        reverb.set(100, 0);
        for _ in 0..2 * FRAME_SAMPLES {
            reverb.run(1.0, true);
        }
        reverb.set(0, 0);
        assert!(reverb.ringing());
        let left = reverb.left;
        // The voice no longer goes in, so the ring gets no longer.
        assert_ne!(reverb.run(1.0, true), 0.0);
        assert_eq!(reverb.left, left - 1);
        reverb.clear();
        assert_eq!(reverb.run(0.0, false), 0.0);
    }

    #[test]
    fn full_scale_stays_bounded_in_the_largest_room() {
        let mut reverb = Reverb::new();
        reverb.set(100, 100);
        let loudest = (0..10 * SAMPLE_RATE)
            .map(|index| {
                let sample = if index % 40 < 20 { 1.0 } else { -1.0 };
                reverb.run(sample, true).abs()
            })
            .fold(0.0, f64::max);
        // More than the lines can add up to, were every echo to fall together.
        assert!(loudest < 30.0, "{loudest}");
    }
}
