// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The Motion JPEG encoder a screen recording falls back to without a working H.264 encoder:
//! the game's own JPEG encoder ([`super::jpeg`]) on the pictures its budget says are due
//! ([`crate::capture::screen::budget`]), each one a whole picture and so a key frame. It reads
//! the clock only for how long a picture took to encode; the pictures' own times drive the rest.

use std::time::{Duration, Instant};

use romevi_session::mp4::{Codec, Sample};
use romevi_session::record::PART_MAX;
use romevi_session::screen::{TIMESCALE, Video};

use super::super::budget::Budget;
use super::super::convert::Range;
use super::VideoEncoder;
use super::jpeg::Encoder;

/// The bytes a fragment's boxes may take beside one picture, so that a picture plus them fits
/// a part.
const FRAGMENT_ROOM: usize = 1024;
/// Nanoseconds a second.
const NANOS: u64 = 1_000_000_000;

/// The fallback encoder of one recording.
pub(super) struct Fallback {
    encoder: Encoder,
    budget: Budget,
    /// When the last picture came, and when the last one encoded did, in ticks.
    last_seen: Option<u64>,
    last_encoded: Option<u64>,
}

impl Fallback {
    /// For `width` by `height` pictures, keeping to `video`'s bitrate and frame rate.
    pub(super) fn new(width: u32, height: u32, video: Video) -> Self {
        Self {
            encoder: Encoder::new(width, height),
            budget: Budget::new(video.kbps, video.fps),
            last_seen: None,
            last_encoded: None,
        }
    }

    /// `nv12` encoded at the budget's quality, or lower while it would not fit a part.
    fn encoded(&mut self, nv12: &[u8]) -> Vec<u8> {
        let mut quality = self.budget.quality();
        loop {
            let picture = self.encoder.encode(nv12, quality);
            match Budget::lower(quality) {
                Some(lower) if picture.len() + FRAGMENT_ROOM > PART_MAX => quality = lower,
                _ => return picture,
            }
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How long a picture is said to take to encode on this thread, instead of the time it took: a
    /// test's result is then the same on every PC.
    pub(in crate::capture::screen) static SAID_TO_TAKE: std::cell::Cell<Option<Duration>> =
        const { std::cell::Cell::new(None) };
}

/// How long the picture begun at `begun` took to encode.
fn took(begun: Instant) -> Duration {
    #[cfg(test)]
    if let Some(said) = SAID_TO_TAKE.get() {
        return said;
    }
    begun.elapsed()
}

/// The time from `earlier` to `later` ticks.
fn between(earlier: u64, later: u64) -> Duration {
    let ticks = later.saturating_sub(earlier);
    Duration::from_nanos(ticks.saturating_mul(NANOS) / u64::from(TIMESCALE))
}

impl VideoEncoder for Fallback {
    fn codec(&self) -> Codec {
        Codec::Jpeg
    }

    fn range(&self) -> Range {
        Range::Full
    }

    fn due(&mut self, at: u64) -> bool {
        if let Some(last) = self.last_seen {
            self.budget.pass(between(last, at));
        }
        self.last_seen = Some(at);
        self.budget
            .due(self.last_encoded.map(|last| between(last, at)))
    }

    fn header(&self) -> Option<Vec<u8>> {
        None
    }

    fn frame(&mut self, nv12: &[u8], at: u64) -> Result<Vec<Sample>, String> {
        let begun = Instant::now();
        let picture = self.encoded(nv12);
        self.budget.spent(picture.len(), took(begun));
        self.last_encoded = Some(at);
        Ok(vec![Sample {
            stream: picture,
            at,
        }])
    }

    fn end(&mut self) -> Vec<Sample> {
        Vec::new()
    }
}
