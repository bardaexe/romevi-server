// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The picture of a screen recording (protocol 42, `player:RecordScreen`): how wide, how many
//! frames a second and at what bitrate the game records, each within limits the game and the
//! server both keep ([`Video::clamped`]). A screen recording is H.264 in a fragmented MP4 file
//! ([`crate::mp4`]), whose times count [`TIMESCALE`] a second; its sound, if it has any, is AAC beside
//! it. On a PC without a working H.264 encoder the picture is Motion JPEG in the same file, at the
//! same bitrate, at most [`FALLBACK_FRAME_RATE_MOST`] frames a second.

use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

/// The widths a screen recording may be, in pixels.
pub const WIDTHS: RangeInclusive<u32> = 320..=1280;
/// The width a script that names none gets.
pub const DEFAULT_WIDTH: u32 = 640;
/// The frames a second a screen recording may take.
pub const FRAME_RATES: RangeInclusive<u32> = 5..=30;
/// The frames a second a script that names none gets.
pub const DEFAULT_FRAME_RATE: u32 = 15;
/// The most frames a second a Motion JPEG recording takes (made without an H.264 encoder):
/// every frame is a whole picture, so fewer and larger ones keep to the bitrate.
pub const FALLBACK_FRAME_RATE_MOST: u32 = 15;
/// The bitrates a screen recording may be encoded at, in kbit/s.
pub const BITRATES: RangeInclusive<u32> = 200..=4000;
/// The bitrate a script that names none gets, in kbit/s.
pub const DEFAULT_BITRATE: u32 = 800;
/// The ticks a second of a screen recording's times (the MP4 track's timescale): 90 kHz, as
/// video usually counts. A frame's time is the moment it was taken, so a frame rate that does
/// not divide it loses nothing.
pub const TIMESCALE: u32 = 90_000;
/// The samples a second of a recording's sound, which are its track's ticks too.
pub const SOUND_RATE: u32 = 48_000;
/// The channels of a recording's sound: left and right.
pub const SOUND_CHANNELS: u16 = 2;
/// The samples (of each channel) one unit of a recording's sound holds: AAC's.
pub const SOUND_UNIT: u32 = 1024;
/// The bytes a second a recording's sound is encoded at: 96 kbit/s.
pub const SOUND_BYTES_PER_SECOND: u32 = 12_000;
/// Bytes a kbit/s is a second.
const BYTES_PER_KBIT: u64 = 1000 / 8;
/// How much faster than its bitrate a screen recording's bytes may come, as a fraction: the
/// encoder misses its rate for a while, and the MP4 boxes add a little.
const ROOM: (u64, u64) = (3, 2);

/// What a screen recording's picture is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Video {
    /// The most pixels wide: the game's picture is scaled down by whole steps to fit.
    pub width: u32,
    /// Frames a second.
    pub fps: u32,
    /// The encoder's bitrate, in kbit/s.
    pub kbps: u32,
}

impl Default for Video {
    fn default() -> Self {
        Self {
            width: DEFAULT_WIDTH,
            fps: DEFAULT_FRAME_RATE,
            kbps: DEFAULT_BITRATE,
        }
    }
}

impl Video {
    /// Each within its limits.
    pub fn clamped(self) -> Self {
        let clamp =
            |value: u32, range: &RangeInclusive<u32>| value.clamp(*range.start(), *range.end());
        Self {
            width: clamp(self.width, &WIDTHS),
            fps: clamp(self.fps, &FRAME_RATES),
            kbps: clamp(self.kbps, &BITRATES),
        }
    }

    /// Whether each is within its limits, as the game checks an order.
    pub fn fits(&self) -> bool {
        self.clamped() == *self
    }

    /// The most bytes a second its parts may come at, with or without `sound`: its bitrate and the
    /// sound's, with room.
    pub fn bytes_per_second(&self, sound: bool) -> u64 {
        let sound = if sound { SOUND_BYTES_PER_SECOND } else { 0 };
        (u64::from(self.kbps) * BYTES_PER_KBIT + u64::from(sound)) * ROOM.0 / ROOM.1
    }

    /// The ticks of [`TIMESCALE`] a frame lasts, about.
    pub fn ticks_per_frame(&self) -> u32 {
        TIMESCALE / self.fps.max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_videos_numbers_are_kept_within_their_limits() {
        assert!(Video::default().fits());
        let wild = Video {
            width: 4000,
            fps: 1,
            kbps: 99_999,
        };
        assert!(!wild.fits());
        assert_eq!(
            wild.clamped(),
            Video {
                width: 1280,
                fps: 5,
                kbps: 4000
            }
        );
        // 800 kbit/s is 100 000 bytes a second; with room, half as much again.
        assert_eq!(Video::default().bytes_per_second(false), 150_000);
        assert_eq!(Video::default().bytes_per_second(true), 168_000);
        assert_eq!(Video::default().ticks_per_frame(), 6000);
        for fps in FRAME_RATES {
            let video = Video {
                fps,
                ..Video::default()
            };
            let second = video.ticks_per_frame() * fps;
            assert!(
                second <= TIMESCALE && TIMESCALE - second < fps,
                "{fps} frames a second"
            );
        }
    }
}
