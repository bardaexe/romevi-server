// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 9044104:
// `mods/sixm/src/voice.rs` (the order of a captured frame in `Audio::new`'s worker: filter, then
// level, then gate; a `VoiceLevel` per remote speaker and `boosted` on the output). Changed by
// the ROME VI contributors, 2026: as the stages of `romevi_voice` (`CaptureStage`,
// `PlaybackStage`), with the player's settings taken as arguments.

//! What the game does to speech on its way: noise suppression, levelling and the open
//! microphone's gate between the microphone and the encoder ([`Capture`]); each voice levelled
//! and the mix's peaks rolled off between the decoder and the speakers ([`Playback`]).

mod filter;
mod gate;
mod level;

use std::{collections::HashMap, time::Instant};

use romevi_voice::stages::{CaptureStage, Capturing, PlaybackStage};

pub(crate) use gate::still_with_page;

/// The microphone's chain: filter, level, gate.
#[derive(Default)]
pub(crate) struct Capture {
    filter: filter::CaptureFilter,
    level: level::VoiceLevel,
    gate: gate::SpeechGate,
}

impl CaptureStage for Capture {
    fn frame(
        &mut self,
        at: Instant,
        mut samples: Vec<f32>,
        how: &Capturing,
        send: &mut dyn FnMut(Instant, &[f32]),
    ) {
        let mode = gate::Mode {
            open: how.open_microphone,
            push: how.key_held,
        };
        let speech = self.filter.process(
            &mut samples,
            how.noise_suppression,
            how.microphone_percent,
            mode.open,
        );
        self.level.frame(&mut samples);
        self.gate.feed(at, samples, speech, mode, send);
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

/// The speakers' chain: each voice levelled on its own, the mix's peaks rolled off.
#[derive(Default)]
pub(crate) struct Playback {
    levels: HashMap<u64, level::VoiceLevel>,
}

impl PlaybackStage for Playback {
    fn speaker(&mut self, speaker: u64, samples: &mut [f32]) {
        self.levels.entry(speaker).or_default().frame(samples);
    }

    fn forget(&mut self, speaker: u64) {
        self.levels.remove(&speaker);
    }

    fn output(&mut self, stereo: &mut [f32], volume_percent: u16) {
        for sample in stereo {
            *sample = level::boosted(*sample, volume_percent);
        }
    }
}

#[cfg(test)]
mod tests;
