// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a screen recording's encoder does: NV12 pictures in, H.264 access units out (Annex B,
//! as `romevi_session::mp4::Writer` takes them), each with the time it is shown. The one the
//! game uses is Windows' own ([`media_foundation`]); ROME VI ships no video codec.

pub(super) mod media_foundation;
pub(super) mod platform;
pub(super) mod stream;

use romevi_session::mp4::Sample;
use romevi_session::screen::Video;

/// Why a recording is refused on a PC whose Windows has no H.264 encoder (an N edition without
/// its media features, or a Wine without one).
pub(crate) const NO_ENCODER: &str = "this PC has no video encoder that works";

/// What makes an encoder for a `width` by `height` picture: [`windows`], or a test's.
pub(crate) type Make = fn(u32, u32, Video) -> Result<Box<dyn VideoEncoder>, String>;

/// An H.264 encoder.
pub(crate) trait VideoEncoder {
    /// The parameter sets the encoder said before its first frame, if it said them (they also
    /// come before its key frames).
    fn header(&self) -> Option<Vec<u8>>;

    /// Encode `nv12`, shown at `at` ticks (`romevi_session::screen::TIMESCALE`): the access
    /// units it gave back, which may be of earlier pictures.
    fn frame(&mut self, nv12: &[u8], at: u64) -> Result<Vec<Sample>, String>;

    /// No more pictures: the access units it still held.
    fn end(&mut self) -> Vec<Sample>;
}

/// An H.264 encoder of Windows' that proved itself on a few pictures, for a `width` by `height` picture at `video`'s frame rate and
/// bitrate, or why there is none ([`NO_ENCODER`] and what Windows said). Made and used on one
/// thread, which COM is started on first.
pub(crate) fn windows(
    width: u32,
    height: u32,
    video: Video,
) -> Result<Box<dyn VideoEncoder>, String> {
    media_foundation::Encoder::new(width, height, video)
        .map(|encoder| Box::new(encoder) as Box<dyn VideoEncoder>)
        .map_err(|why| format!("{NO_ENCODER} ({why})"))
}
