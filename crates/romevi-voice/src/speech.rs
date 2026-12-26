// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether a frame that goes out has a voice in it. The open microphone sends only speech, but a held
//! talk key sends everything, silence too: that is heard as nothing, and no mouth moves for it.

use std::time::{Duration, Instant};

/// How loud (root mean square, of full scale) a frame with a voice in it is at least. A game raises a quiet
/// voice towards 0.11 before it sends it, by up to 16 times, and leaves what is under 0.0015 as it is: what it
/// took for silence stays under this however far it was raised.
const VOICE: f32 = 0.03;
/// A voice goes on this long after its last such frame: the gaps between words and the soft ends of words
/// are no pause.
pub(crate) const VOICE_HOLD: Duration = Duration::from_millis(300);

/// Whether `samples` have a voice in them, going by how loud they are.
pub(crate) fn has_voice(samples: &[f32]) -> bool {
    let finite = || samples.iter().filter(|sample| sample.is_finite());
    let energy: f32 = finite().map(|sample| sample * sample).sum();
    energy >= VOICE * VOICE * samples.len().max(1) as f32
}

/// Whether a voice last there at `last` goes on at `now`.
pub(crate) fn goes_on(last: Option<Instant>, now: Instant) -> bool {
    last.is_some_and(|last| now.saturating_duration_since(last) < VOICE_HOLD)
}

/// A frame of a speaker as it was played.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Spoken {
    pub(crate) speaker: u64,
    /// It is in the recording of the game under way.
    pub(crate) recorded: bool,
    /// It has a voice in it.
    pub(crate) voice: bool,
}

impl Spoken {
    /// `samples` of `speaker`.
    pub(crate) fn of(speaker: u64, recorded: bool, samples: &[f32]) -> Self {
        Self {
            speaker,
            recorded,
            voice: has_voice(samples),
        }
    }
}

/// What was last heard of a speaker.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LastHeard {
    pub(crate) at: Instant,
    /// It went into a recording of the game.
    pub(crate) recorded: bool,
    /// When a frame last had a voice in it.
    pub(crate) voice: Option<Instant>,
}

impl LastHeard {
    /// The same after the frame `spoken` was played at `now`.
    pub(crate) fn after(before: Option<&Self>, spoken: Spoken, now: Instant) -> Self {
        let voice = before.and_then(|before| before.voice);
        Self {
            at: now,
            recorded: spoken.recorded,
            voice: if spoken.voice { Some(now) } else { voice },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FRAME_SAMPLES;

    fn tone(size: f32) -> Vec<f32> {
        let sample = |at: usize| (at as f32 * 0.1).sin() * size;
        (0..FRAME_SAMPLES).map(sample).collect()
    }

    #[test]
    fn silence_and_raised_hiss_are_no_voice_and_quiet_speech_is() {
        assert!(!has_voice(&[]) && !has_voice(&[0.0; FRAME_SAMPLES]));
        assert!(!has_voice(&[f32::NAN; FRAME_SAMPLES]));
        // The loudest that a game takes for silence, raised as far as it raises anything.
        let hiss = 0.0015 * 16.0 * std::f32::consts::SQRT_2;
        assert!(!has_voice(&tone(hiss)));
        // Half as loud as a game makes a quiet voice.
        assert!(has_voice(&tone(0.055 * std::f32::consts::SQRT_2)));
    }
}
