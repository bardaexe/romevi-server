// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a screen recording's encoder does: NV12 pictures in, frames out (H.264 access units in
//! Annex B, or whole JPEG pictures, as `romevi_session::mp4::Writer` takes them), each with the
//! time it is shown. The one the game uses is Windows' own H.264 encoder ([`media_foundation`]);
//! ROME VI ships no H.264 codec. On a PC without one that works (an N edition without its media
//! features, Wine or Proton) the game's own Motion JPEG encoder ([`fallback`]) records instead.

mod fallback;
mod jpeg;
mod media_foundation;
mod platform;
mod stream;

use std::time::Duration;

use romevi_session::mp4::{Codec, Sample};
use romevi_session::screen::Video;

use super::convert::Range;

/// A video encoder.
pub(crate) trait VideoEncoder {
    /// The codec its frames are in.
    fn codec(&self) -> Codec;

    /// The range of the pictures it takes (`Video` for H.264, `Full` for JPEG).
    fn range(&self) -> Range;

    /// How often it wants a picture, when not at the recording's frame rate.
    fn interval(&self) -> Option<Duration> {
        None
    }

    /// The parameter sets the encoder said before its first frame, if it said them (they also
    /// come before its key frames).
    fn header(&self) -> Option<Vec<u8>>;

    /// Encode `nv12`, shown at `at` ticks (`romevi_session::screen::TIMESCALE`): the frames it
    /// gave back, which may be of earlier pictures, or none for a picture it skips.
    fn frame(&mut self, nv12: &[u8], at: u64) -> Result<Vec<Sample>, String>;

    /// No more pictures: the frames it still held.
    fn end(&mut self) -> Vec<Sample>;
}

/// Windows' H.264 encoder for a `width` by `height` picture at `video`'s frame rate and
/// bitrate, or what Windows said when there is none. Made and used on one thread, which COM is
/// started on first.
pub(crate) fn windows(
    width: u32,
    height: u32,
    video: Video,
) -> Result<Box<dyn VideoEncoder>, String> {
    media_foundation::Encoder::new(width, height, video)
        .map(|encoder| Box::new(encoder) as Box<dyn VideoEncoder>)
}

/// The game's own Motion JPEG encoder for a `width` by `height` picture, keeping to `video`'s
/// bitrate.
pub(crate) fn jpeg(width: u32, height: u32, video: Video) -> Box<dyn VideoEncoder> {
    Box::new(fallback::Fallback::new(width, height, video))
}
