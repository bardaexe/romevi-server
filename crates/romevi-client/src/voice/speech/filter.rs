// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 9044104:
// `mods/sixm/src/voice.rs` (`CaptureFilter` with its `Default` and `process`; `MODEL_FRAME`).
// Changed by the ROME VI contributors, 2026: stays at 48 kHz (no reduction to 16 kHz), so one
// 40 ms frame is four model frames, changed in place; the high-pass filter keeps FasterMP's
// corner, its coefficient computed for 48 kHz; the numbers named; returns the frame's speech
// likelihood.

//! Noise suppression (the RNNoise model, through `nnnoiseless`) and a high-pass filter, before
//! the microphone's volume, so quiet room noise is not raised with the voice.

use nnnoiseless::DenoiseState;
use romevi_voice::{FRAME_SAMPLES, SAMPLE_RATE};

use super::level::boosted;

/// Samples of one model frame: 10 ms at 48 kHz.
pub(crate) const MODEL_FRAME: usize = DenoiseState::FRAME_SIZE;
/// Model frames in one voice frame.
const MODEL_FRAMES: usize = FRAME_SAMPLES / MODEL_FRAME;
const _: () = assert!(MODEL_FRAMES * MODEL_FRAME == FRAME_SAMPLES && MODEL_FRAMES == 4);
/// The model works on samples at the scale of 16-bit values.
const MODEL_SCALE: f32 = 32767.0;
/// The least the residual noise between words is let through at.
const RESIDUAL_FLOOR: f32 = 0.24;
/// Above the floor, how much more speech lets through: at full speech, everything.
const RESIDUAL_RANGE: f32 = 1.0 - RESIDUAL_FLOOR;
/// The speech likelihood where the taper starts to open.
const OPENS_FROM: f32 = 0.08;
/// Over how much more likelihood it opens fully.
const OPENS_OVER: f32 = 0.36;
/// How fast it opens for speech, per model frame.
const OPENING: f32 = 0.90;
/// How fast it closes after, per model frame: slowly enough to keep word endings.
const CLOSING: f32 = 0.10;
/// The high-pass filter's corner, in hertz: FasterMP's pole of 0.98 at 16 kHz.
const HIGH_PASS_HZ: f32 = 51.4;

/// The microphone's filter: one per microphone, kept between frames.
pub(crate) struct CaptureFilter {
    model: Option<Box<DenoiseState<'static>>>,
    residual_gain: f32,
    previous: f32,
    high_pass: f32,
    /// The high-pass filter's pole at the voice's sample rate.
    pole: f32,
}

impl Default for CaptureFilter {
    fn default() -> Self {
        Self {
            model: None,
            residual_gain: 1.0,
            previous: 0.0,
            high_pass: 0.0,
            pole: (-std::f32::consts::TAU * HIGH_PASS_HZ / SAMPLE_RATE as f32).exp(),
        }
    }
}

impl CaptureFilter {
    /// Filters one frame in place: noise taken out when `suppress`, the speech likelihood
    /// measured when `suppress` or `detect`, the low rumble taken out, and the microphone's
    /// volume `gain` (percent) put on. Returns the frame's highest speech likelihood, 0 to 1
    /// (0 when nothing measured it).
    pub(crate) fn process(
        &mut self,
        frame: &mut [f32],
        suppress: bool,
        gain: u16,
        detect: bool,
    ) -> f32 {
        let mut speech: f32 = 0.0;
        if suppress || detect {
            let model = self.model.get_or_insert_with(DenoiseState::new);
            let mut input = [0.0; MODEL_FRAME];
            let mut clean = [0.0; MODEL_FRAME];
            for chunk in frame.as_chunks_mut::<MODEL_FRAME>().0 {
                for (out, &sample) in input.iter_mut().zip(chunk.iter()) {
                    *out = sample * MODEL_SCALE;
                }
                let likelihood = model.process_frame(&mut clean, &input);
                speech = speech.max(likelihood);
                if !suppress {
                    continue;
                }
                // Taper residual noise between words, not a hard gate. Open quickly for speech
                // and close slowly enough to keep word endings intact.
                let target = RESIDUAL_FLOOR
                    + RESIDUAL_RANGE * ((likelihood - OPENS_FROM) / OPENS_OVER).clamp(0.0, 1.0);
                let speed = if target > self.residual_gain {
                    OPENING
                } else {
                    CLOSING
                };
                self.residual_gain += (target - self.residual_gain) * speed;
                for (out, sample) in chunk.iter_mut().zip(clean) {
                    *out = sample * self.residual_gain / MODEL_SCALE;
                }
            }
        } else {
            self.model = None;
            self.residual_gain = 1.0;
        }
        for sample in frame.iter_mut() {
            self.high_pass = *sample - self.previous + self.pole * self.high_pass;
            self.previous = *sample;
            *sample = boosted(self.high_pass, gain);
        }
        speech
    }
}
