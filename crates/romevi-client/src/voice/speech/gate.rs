// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 9044104:
// `mods/sixm/src/voice.rs` (`SpeechGate` and its `feed`; `PRE`, `HANG`, `SPEECH`, `HOLD`, `AUTO`,
// `PUSH`; `still_the_uis`, here `still_with_page`). Changed by the ROME VI contributors, 2026:
// 40 ms frames (three held back, for as long as they can still be sent); a `Mode` of two
// booleans instead of the bit set (the radio bits are not taken); frames as slices.

//! Telling speech from silence for the open microphone, and the talk key's rule for pages.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// Frames held back while the open microphone waits for speech: 120 ms, so the start of a word
/// is not cut.
pub(crate) const PRE_ROLL_FRAMES: usize = 3;
/// How old a held-back frame may be and still go out once speech starts.
pub(crate) const PRE_ROLL_FRESH: Duration = Duration::from_millis(160);
/// How long after the last frame of speech the open microphone still sends.
pub(crate) const HANG: Duration = Duration::from_millis(400);
/// The speech likelihood from which a frame counts as speech.
pub(crate) const SPEECH: f32 = 0.60;

/// How the microphone is open for a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Mode {
    /// The open microphone listens: frames of speech go out, with a little before and after.
    pub(crate) open: bool,
    /// The talk key is held: every frame goes out.
    pub(crate) push: bool,
}

/// The open microphone's gate: holds a few frames back until speech starts, then sends them
/// and everything until speech has stopped for [`HANG`].
#[derive(Default)]
pub(crate) struct SpeechGate {
    pending: VecDeque<(Instant, Vec<f32>)>,
    last: Option<Instant>,
}

impl SpeechGate {
    /// One frame captured `at`, with its speech likelihood: calls `send` for each frame that
    /// goes out now, oldest first, with the time it was captured.
    pub(crate) fn feed(
        &mut self,
        at: Instant,
        frame: Vec<f32>,
        speech: f32,
        mode: Mode,
        mut send: impl FnMut(Instant, &[f32]),
    ) {
        if mode.open && speech >= SPEECH {
            self.last = Some(at);
        }
        let speaking = self
            .last
            .is_some_and(|t| at.saturating_duration_since(t) <= HANG);
        if mode.push || speaking {
            for (time, pcm) in self.pending.drain(..) {
                // Keep the time it was captured: expired audio never looks new.
                if at.saturating_duration_since(time) <= PRE_ROLL_FRESH {
                    send(time, &pcm);
                }
            }
            send(at, &frame);
        } else if mode.open {
            if self.pending.len() == PRE_ROLL_FRAMES {
                self.pending.pop_front();
            }
            self.pending.push_back((at, frame));
        }
    }
}

/// Whether a held talk key belongs to a page: held while a page had the keyboard, it does not
/// open the microphone after it either, until it is let go and pressed again. `was`: what this
/// said last time.
pub(crate) fn still_with_page(key: bool, page: bool, was: bool) -> bool {
    key && (page || was)
}
