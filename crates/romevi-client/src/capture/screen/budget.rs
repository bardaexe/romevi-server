// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a Motion JPEG recording (made without an H.264 encoder, [`super::encoder`]) spends: never
//! more bytes than its bitrate allows, so the server's read rate holds as it does for H.264.
//! It gives up, in order, picture size (once, at the start: [`fallback_width`]), quality, then
//! frames ([`Budget`]). Pure: times and sizes are arguments.

use std::time::Duration;

use romevi_session::screen::{FALLBACK_FRAME_RATE_MOST, WIDTHS};

/// Bytes a kbit/s is a second.
const BYTES_PER_KBIT: u64 = 1000 / 8;
/// About how many bytes a pixel takes at the lowest quality, as a fraction: measured on moving
/// synthetic pictures at 640x360 (12.6 to 15.5 KB a frame at the lowest qualities). On pictures of the
/// game the widths it gives left 12 to 15 frames a second at 800 kbit/s, and 8 to 13 at 1500.
const ESTIMATED_BYTES_PER_PIXEL: (u64, u64) = (7, 100);
/// The frames a second the picture's width is chosen to keep at its lowest quality: fewer look
/// like a slide show.
const SMOOTH_FRAME_RATE: u64 = 8;
/// The qualities a picture is encoded at, lowest first, and where a recording starts.
const QUALITIES: [u32; 6] = [20, 30, 40, 50, 60, 70];
const START_QUALITY: usize = 2;
/// How many times its encoding time a frame's interval is at least: the encoder takes at most
/// an eighth of the recording thread's time.
const ENCODE_TIME_SHARE: u32 = 8;
/// A frame up to this share of an interval early is still due (the grabs' timing jitters).
const EARLY_SHARE: u32 = 4;
/// How often the quality is reviewed.
const REVIEW_EVERY: Duration = Duration::from_secs(1);
/// More than one in this many frames skipped for want of bytes, in a review, lowers the quality.
const STARVED_SHARE: u32 = 5;
/// A bucket that never fell below one in this many of its bytes, in a review, raises it.
const IDLE_SHARE: u64 = 4;
/// How much a new measure counts in a smoothed one, as a fraction.
const SMOOTHING: (u64, u64) = (1, 4);

/// The width a Motion JPEG recording asked `asked_width` wide at `kbps` is made at, for a
/// picture of `aspect` (width, height): the widest of the asked width and its halves whose
/// frames, at the lowest quality, fit the bitrate [`SMOOTH_FRAME_RATE`] times a second; never
/// under the least width.
pub(crate) fn fallback_width(aspect: (u32, u32), asked_width: u32, kbps: u32) -> u32 {
    let least = *WIDTHS.start();
    let budget = u64::from(kbps) * BYTES_PER_KBIT;
    let fits = |width: u32| {
        let height = u64::from(width) * u64::from(aspect.1) / u64::from(aspect.0.max(1));
        let bytes =
            u64::from(width) * height * ESTIMATED_BYTES_PER_PIXEL.0 / ESTIMATED_BYTES_PER_PIXEL.1;
        bytes * SMOOTH_FRAME_RATE <= budget
    };
    std::iter::successors(Some(asked_width), |width| Some(width / 2))
        .take_while(|width| *width >= least)
        .find(|width| fits(*width))
        .unwrap_or(least)
}

/// The bytes and frames of a Motion JPEG recording: a bucket filled at the bitrate, up to a
/// second's worth, that each frame is paid from.
pub(crate) struct Budget {
    /// Bytes a second, and the most the bucket holds.
    rate: u64,
    /// Bytes in the bucket: below zero after a frame larger than it held.
    bucket: i64,
    /// The interval the asked frame rate gives.
    frame_interval: Duration,
    quality: usize,
    /// Smoothed: a frame's bytes, and the time one takes to encode.
    frame_bytes: u64,
    encode_time: Duration,
    /// Since the last review: the time, the frames due, those skipped for want of bytes, and the
    /// least the bucket held.
    since_review: Duration,
    due: u32,
    starved: u32,
    lowest: i64,
}

impl Budget {
    /// A budget for `kbps` at most `fps` frames a second (and never more than
    /// [`FALLBACK_FRAME_RATE_MOST`]).
    pub(crate) fn new(kbps: u32, fps: u32) -> Self {
        let rate = u64::from(kbps) * BYTES_PER_KBIT;
        let fps = fps.clamp(1, FALLBACK_FRAME_RATE_MOST);
        Self {
            rate,
            bucket: 0,
            frame_interval: Duration::from_secs(1) / fps,
            quality: START_QUALITY,
            frame_bytes: 0,
            encode_time: Duration::ZERO,
            since_review: Duration::ZERO,
            due: 0,
            starved: 0,
            lowest: i64::MAX,
        }
    }

    /// The quality the next frame is encoded at.
    pub(crate) fn quality(&self) -> u32 {
        QUALITIES[self.quality]
    }

    /// The quality one step below `quality`, if there is one (a frame too large for a part is
    /// encoded again at it).
    pub(crate) fn lower(quality: u32) -> Option<u32> {
        QUALITIES.iter().rev().copied().find(|step| *step < quality)
    }

    /// How often a frame is wanted: the frame rate's interval, and at least
    /// [`ENCODE_TIME_SHARE`] times the time one takes to encode.
    pub(crate) fn interval(&self) -> Duration {
        self.frame_interval
            .max(self.encode_time * ENCODE_TIME_SHARE)
    }

    /// `elapsed` passed: the bucket fills, and the quality is reviewed when a review is due.
    pub(crate) fn pass(&mut self, elapsed: Duration) {
        let added = u128::from(self.rate) * elapsed.as_nanos() / Duration::from_secs(1).as_nanos();
        let added = i64::try_from(added).unwrap_or(i64::MAX);
        let most = i64::try_from(self.rate).unwrap_or(i64::MAX);
        self.bucket = self.bucket.saturating_add(added).min(most);
        self.lowest = self.lowest.min(self.bucket);
        self.since_review += elapsed;
        if self.since_review >= REVIEW_EVERY {
            self.review();
        }
    }

    /// Whether a frame `since_last` after the last one encoded (none: no frame was yet) is to be
    /// encoded now.
    pub(crate) fn due(&mut self, since_last: Option<Duration>) -> bool {
        let interval = self.interval();
        if since_last.is_some_and(|since| since + interval / EARLY_SHARE < interval) {
            return false;
        }
        self.due += 1;
        // A picture larger than the bucket is paid from a full one, and waited for after.
        let price = self.frame_bytes.min(self.rate);
        let affordable = self.bucket >= i64::try_from(price).unwrap_or(i64::MAX);
        if !affordable {
            self.starved += 1;
        }
        affordable
    }

    /// A frame of `bytes` was encoded in `encode_time`: it is paid for.
    pub(crate) fn spent(&mut self, bytes: usize, encode_time: Duration) {
        let bytes = bytes as u64;
        self.bucket = self
            .bucket
            .saturating_sub(i64::try_from(bytes).unwrap_or(i64::MAX));
        self.lowest = self.lowest.min(self.bucket);
        self.frame_bytes = if self.frame_bytes == 0 {
            bytes
        } else {
            smooth(self.frame_bytes, bytes)
        };
        self.encode_time = if self.encode_time.is_zero() {
            encode_time
        } else {
            Duration::from_nanos(smooth(
                self.encode_time.as_nanos() as u64,
                encode_time.as_nanos() as u64,
            ))
        };
    }

    /// A second's review: starved, the quality steps down; idle, up.
    fn review(&mut self) {
        let most = i64::try_from(self.rate).unwrap_or(i64::MAX);
        if self.starved * STARVED_SHARE > self.due {
            self.quality = self.quality.saturating_sub(1);
        } else if self.lowest > most / IDLE_SHARE as i64 && self.quality + 1 < QUALITIES.len() {
            self.quality += 1;
        }
        self.since_review = Duration::ZERO;
        self.due = 0;
        self.starved = 0;
        self.lowest = self.bucket;
    }
}

/// `old` with `new` counted in at [`SMOOTHING`].
fn smooth(old: u64, new: u64) -> u64 {
    (old * (SMOOTHING.1 - SMOOTHING.0) + new * SMOOTHING.0) / SMOOTHING.1
}

#[cfg(test)]
mod tests;
