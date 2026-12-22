// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One speaker's way through an effect: high-pass, soft clipping, static, low-pass, the echo of
//! a room, then the effect's own loudness; and what is left to play once the voice stops (the
//! closing burst, and the room ringing out).
use romevi_session::voice_effect::{FULL_VOLUME, NO_EFFECT, VoiceEffect};

use super::{
    filter::{Filter, Pass},
    reverb::Reverb,
    shape::{CLOSE_BURST, Drive, Noise, burst_level, click_level, static_level},
};

/// The loudest sample a chain takes or gives, of full scale: twice, as the loudest effect makes
/// a voice at full scale. The mixer's output is kept within full scale after.
const LOUDEST: f64 = 2.0;

/// Where a voice is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// It says nothing (its room may still ring).
    Idle,
    /// It speaks; this many samples since it started.
    Speaking(usize),
    /// It stopped; this many samples of the closing burst are played.
    Closing(usize),
}

/// The effect one speaker's voice goes through, and what it remembers of the voice.
#[derive(Debug)]
pub(super) struct Chain {
    /// The effect now, or the last one while its tail plays.
    effect: VoiceEffect,
    phase: Phase,
    noise: Noise,
    highpass: Filter,
    drive: Option<Drive>,
    lowpass: Filter,
    reverb: Reverb,
    /// The effect's loudness, 1 as it is.
    volume: f64,
}

/// `sample` within what a chain takes; one that is not a number is silence.
fn bounded(sample: f64) -> f64 {
    if sample.is_nan() {
        0.0
    } else {
        sample.clamp(-LOUDEST, LOUDEST)
    }
}

impl Chain {
    /// A chain without a voice, everything it will need set aside.
    pub(super) fn new() -> Self {
        Self {
            effect: VoiceEffect::neutral(NO_EFFECT),
            phase: Phase::Idle,
            noise: Noise::new(0),
            highpass: Filter::new(Pass::High),
            drive: None,
            lowpass: Filter::new(Pass::Low),
            reverb: Reverb::new(),
            volume: 1.0,
        }
    }

    /// Ready for `speaker`, nothing of an earlier voice left.
    pub(super) fn begin(&mut self, speaker: u64) {
        self.noise = Noise::new(speaker);
        self.phase = Phase::Idle;
        self.highpass.clear();
        self.lowpass.clear();
        if self.reverb.ringing() {
            self.reverb.clear();
        }
    }

    /// Takes `effect`'s numbers; what the stages remember stays, so the voice goes on.
    fn take(&mut self, effect: &VoiceEffect) {
        if self.effect == *effect {
            return;
        }
        self.effect = *effect;
        self.highpass.set(effect.highpass);
        self.drive = Drive::new(effect.drive);
        self.lowpass.set(effect.lowpass);
        self.reverb.set(effect.reverb, effect.room);
        self.volume = f64::from(effect.volume) / f64::from(FULL_VOLUME);
    }

    /// The next samples of the voice through `effect`, in place. A voice that had stopped opens
    /// again.
    pub(super) fn speak(&mut self, effect: &VoiceEffect, samples: &mut [f32]) {
        self.take(effect);
        let mut spoken = match self.phase {
            Phase::Speaking(spoken) => spoken,
            Phase::Idle | Phase::Closing(_) => 0,
        };
        let hiss = static_level(self.effect.noise);
        for sample in samples.iter_mut() {
            let level = hiss + click_level(self.effect.squelch, spoken);
            *sample = self.run(bounded(f64::from(*sample)), level, true);
            spoken = spoken.saturating_add(1);
        }
        self.phase = Phase::Speaking(spoken);
        self.settle();
    }

    /// The next samples of what is left after the voice, into `samples`: the room ringing out
    /// and, once the voice is known to have `stopped`, the closing burst. False when there is
    /// nothing (for now, or, once it stopped, at all).
    pub(super) fn tail(&mut self, stopped: bool, samples: &mut [f32]) -> bool {
        if stopped && matches!(self.phase, Phase::Speaking(_)) {
            self.phase = match self.effect.squelch {
                0 => Phase::Idle,
                _ => Phase::Closing(0),
            };
        }
        if !matches!(self.phase, Phase::Closing(_)) && !self.reverb.ringing() {
            return false;
        }
        for sample in samples.iter_mut() {
            let level = self.next_of_burst();
            *sample = self.run(0.0, level, level > 0.0);
        }
        self.settle();
        true
    }

    /// How loud the closing burst's next sample is; 0 while there is no burst.
    fn next_of_burst(&mut self) -> f64 {
        let Phase::Closing(played) = self.phase else {
            return 0.0;
        };
        self.phase = if played + 1 < CLOSE_BURST {
            Phase::Closing(played + 1)
        } else {
            Phase::Idle
        };
        burst_level(self.effect.squelch, played)
    }

    /// Whether nothing is left to play: the voice stopped and so did its tail.
    pub(super) fn is_idle(&self) -> bool {
        self.phase == Phase::Idle && !self.reverb.ringing()
    }

    /// One sample through the stages, with noise at `level`; `voiced`: it goes into the room.
    /// The noise comes after the clipping, which would otherwise lift it to the voice's own
    /// loudness.
    fn run(&mut self, sample: f64, level: f64, voiced: bool) -> f32 {
        let mut value = self.highpass.run(sample);
        if let Some(drive) = self.drive {
            value = drive.run(value);
        }
        if level > 0.0 {
            value += self.noise.sample() * level;
        }
        value = self.lowpass.run(value);
        value += self.reverb.run(value, voiced);
        bounded(value * self.volume) as f32
    }

    fn settle(&mut self) {
        self.highpass.settle();
        self.lowpass.settle();
    }
}

#[cfg(test)]
#[path = "chain_tests.rs"]
mod tests;
