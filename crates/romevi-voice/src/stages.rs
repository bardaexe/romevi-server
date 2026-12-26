// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the game does to speech on its way: between the microphone and the encoder
//! ([`CaptureStage`]: noise suppression, telling speech from silence, evening out loudness) and
//! between the decoder and the speakers ([`PlaybackStage`]). The game brings its own; [`Plain`]
//! passes speech through as it is, for tests and as the default.
use std::time::Instant;

use crate::microphone::Lost;

/// How the microphone is open for one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capturing {
    /// The talk key is held: every frame goes out.
    pub key_held: bool,
    /// The open microphone listens: frames of speech go out.
    pub open_microphone: bool,
    /// Background noise is taken out.
    pub noise_suppression: bool,
    /// The microphone's volume, in percent.
    pub microphone_percent: u16,
}

/// What the game does to speech between the microphone and the encoder.
pub trait CaptureStage: Send {
    /// One captured frame of `FRAME_SAMPLES` samples in −1 to 1, taken at `at`. Calls `send` for
    /// each frame that goes out now, oldest first (a frame held back before speech began may
    /// come before this one).
    fn frame(
        &mut self,
        at: Instant,
        samples: Vec<f32>,
        how: &Capturing,
        send: &mut dyn FnMut(Instant, &[f32]),
    );
    /// The microphone closed or its mode changed: nothing held is sent later.
    fn reset(&mut self);
}

/// Where a recording of the microphone goes (`player:RecordVoice`): every frame captured while
/// it is set, scaled by the microphone's volume, whether or not it is also sent live. The
/// capture worker calls it on its own thread; it must not wait long.
pub trait RecordSink: Send + Sync {
    /// Whether the microphone is opened for the recording at `now`. While this is false and the
    /// player does not talk, the device is closed.
    fn listens(&self, now: Instant) -> bool;

    /// No more frames come, for `why`.
    fn lost(&self, why: Lost);

    /// One captured frame of `FRAME_SAMPLES` samples in −1 to 1, taken at `at`.
    fn frame(&self, at: Instant, samples: &[f32]);
}

/// Where a recording of the game takes voices from: what the player hears of those who let the server
/// record them, and what the player says. The voice workers call it on their own threads; it must
/// neither wait nor fail.
pub trait HeardSink: Send + Sync {
    /// One stereo frame as it goes to the speakers at `at`, with only the recordable speakers in it.
    fn voices(&self, at: Instant, stereo: &[f32]);

    /// One frame of the player's own speech that goes out, taken at `at`, in −1 to 1.
    fn own(&self, at: Instant, mono: &[f32]);
}

/// What the game does to voices between the decoder and the speakers.
pub trait PlaybackStage: Send {
    /// One decoded frame of `speaker`, changed in place.
    fn speaker(&mut self, speaker: u64, samples: &mut [f32]);
    /// `speaker` is gone: what was kept for them goes.
    fn forget(&mut self, speaker: u64);
    /// The mixed stereo frame, at `volume_percent`, changed in place; within −1 to 1 after.
    fn output(&mut self, stereo: &mut [f32], volume_percent: u16);
}

/// The whole of a percentage.
const PERCENT: f32 = 100.0;

/// Speech as it is: sent only while the key is held, scaled by the volumes and kept within
/// −1 to 1.
#[derive(Clone, Copy, Debug, Default)]
pub struct Plain;

/// `samples` scaled by `percent` and kept within −1 to 1 (a sample that is not a number is
/// silence).
pub(crate) fn scale(samples: &mut [f32], percent: u16) {
    let gain = f32::from(percent) / PERCENT;
    for sample in samples {
        *sample = if sample.is_finite() {
            (*sample * gain).clamp(-1.0, 1.0)
        } else {
            0.0
        };
    }
}

impl CaptureStage for Plain {
    fn frame(
        &mut self,
        at: Instant,
        mut samples: Vec<f32>,
        how: &Capturing,
        send: &mut dyn FnMut(Instant, &[f32]),
    ) {
        if how.key_held {
            scale(&mut samples, how.microphone_percent);
            send(at, &samples);
        }
    }

    fn reset(&mut self) {}
}

impl PlaybackStage for Plain {
    fn speaker(&mut self, _speaker: u64, _samples: &mut [f32]) {}

    fn forget(&mut self, _speaker: u64) {}

    fn output(&mut self, stereo: &mut [f32], volume_percent: u16) {
        scale(stereo, volume_percent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_sends_only_with_the_key_and_scales() {
        let how = Capturing {
            key_held: true,
            open_microphone: false,
            noise_suppression: true,
            microphone_percent: 50,
        };
        let mut sent = Vec::new();
        let at = Instant::now();
        Plain.frame(at, vec![0.5, -1.0], &how, &mut |_, s| sent.push(s.to_vec()));
        assert_eq!(sent, [vec![0.25, -0.5]]);
        let open = Capturing {
            key_held: false,
            open_microphone: true,
            ..how
        };
        Plain.frame(at, vec![0.5], &open, &mut |_, s| sent.push(s.to_vec()));
        assert_eq!(sent.len(), 1);
        let mut stereo = [0.8, -0.8, f32::NAN, 0.5];
        Plain.output(&mut stereo, 150);
        assert_eq!(stereo, [1.0, -1.0, 0.0, 0.75]);
    }
}
