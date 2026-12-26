// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Video and sound in pages: H.264 through Windows' own decoder, Motion JPEG through our own, the
//! fix for GStreamer's Ogg demuxer, and the sound's way into a recording of the game.

#[cfg(all(windows, feature = "media"))]
pub mod h264;
pub mod jpeg;
pub mod ogg;
#[cfg(all(windows, feature = "media"))]
pub mod sound_tap;
