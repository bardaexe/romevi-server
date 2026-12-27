// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a screen recording's encoder does: NV12 pictures in, frames out (H.264 access units in
//! Annex B, or whole JPEG pictures, as `romevi_session::mp4::Writer` takes them), each with the
//! time it is shown. The one the game uses is Windows' own H.264 encoder ([`media_foundation`]);
//! ROME VI ships no H.264 codec. On a PC without one that works (an N edition without its media
//! features, Wine or Proton) the game's own Motion JPEG encoder ([`fallback`]) records instead.

mod fallback;
pub(super) mod jpeg;
pub(super) mod media_foundation;
pub(super) mod platform;
pub(super) mod stream;

#[cfg(test)]
pub(super) use fallback::SAID_TO_TAKE;

use romevi_session::mp4::{Codec, Sample};
use romevi_session::screen::Video;

use super::convert::Range;

/// What makes an encoder for a `width` by `height` picture: [`windows`], or a test's.
pub(crate) type Make = fn(u32, u32, Video) -> Result<Box<dyn VideoEncoder>, String>;

/// A video encoder.
pub(crate) trait VideoEncoder {
    /// The codec its frames are in.
    fn codec(&self) -> Codec;

    /// The range of the pictures it takes (`Video` for H.264, `Full` for JPEG).
    fn range(&self) -> Range;

    /// Whether it takes the picture shown at `at` ticks: one it does not is left out, unread.
    fn due(&mut self, _at: u64) -> bool {
        true
    }

    /// The parameter sets the encoder said before its first frame, if it said them (they also
    /// come before its key frames).
    fn header(&self) -> Option<Vec<u8>>;

    /// Encode `nv12`, shown at `at` ticks (`romevi_session::screen::TIMESCALE`): the frames it
    /// gave back, which may be of earlier pictures.
    fn frame(&mut self, nv12: &[u8], at: u64) -> Result<Vec<Sample>, String>;

    /// No more pictures: the frames it still held.
    fn end(&mut self) -> Vec<Sample>;
}

/// An H.264 encoder of Windows' that proved itself on a few pictures, for a `width` by `height`
/// picture at `video`'s frame rate and bitrate, or what went wrong. Made and used on one thread,
/// which COM is started on first.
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
