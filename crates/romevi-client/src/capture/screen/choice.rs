// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which encoder a screen recording uses ([`super::job`]): Windows' H.264 encoder when it can be
//! made, else the game's own Motion JPEG ([`super::encoder::jpeg`]), at a width its budget
//! affords ([`super::budget::fallback_width`]). Until the file's header went out the choice may
//! still change: an H.264 encoder that errs, or that gives nothing for [`SILENT_SECONDS`], is
//! replaced by the fallback ([`switch_due`]). Once the header is out, the codec is fixed.

use romevi_session::mp4::{Codec, Sample, Writer};
use romevi_session::screen::Video;

use super::encoder::{self, VideoEncoder};
use super::{budget, convert};

/// How long Windows' encoder may take pictures and give nothing back before the recording falls
/// back to Motion JPEG (a Wine whose encoder starts and then does nothing).
const SILENT_SECONDS: u32 = 3;

/// The encoder a recording uses, its file and the size of its pictures.
pub(super) struct Chosen {
    pub(super) encoder: Box<dyn VideoEncoder>,
    pub(super) writer: Writer,
    pub(super) size: (u32, u32),
    /// Pictures given to the encoder, and frames it gave back.
    given: u32,
    got: usize,
}

/// Whether a recording falls back to Motion JPEG now: its header is not out (`started`), and
/// its H.264 encoder erred (`error`) or took [`SILENT_SECONDS`] of pictures at `fps` (`given`)
/// with no frame back (`got`).
fn switch_due(started: bool, given: u32, got: usize, fps: u32, error: bool) -> bool {
    let silent = got == 0 && given >= SILENT_SECONDS * fps.max(1);
    !started && (error || silent)
}

/// The encoder for a recording of the game's `shown` picture with `video`'s: Windows' H.264 one,
/// or the fallback when there is none. Why neither can be made, if it cannot.
pub(super) fn first(shown: (u32, u32), video: Video) -> Result<Chosen, String> {
    let (width, height) = convert::recorded_size(shown.0, shown.1, video.width);
    match encoder::windows(width, height, video) {
        Ok(encoder) => made(encoder, (width, height)),
        Err(why) => {
            tracing::info!(
                "capture: no H.264 encoder on this PC ({why}): this screen recording is Motion JPEG"
            );
            fallback(shown, video)
        }
    }
}

/// The Motion JPEG encoder for `shown` and `video`, at the width its budget affords.
fn fallback(shown: (u32, u32), video: Video) -> Result<Chosen, String> {
    let most_width = budget::fallback_width(shown, video.width, video.kbps);
    let (width, height) = convert::recorded_size(shown.0, shown.1, most_width);
    made(encoder::jpeg(width, height, video), (width, height))
}

fn made(encoder: Box<dyn VideoEncoder>, size: (u32, u32)) -> Result<Chosen, String> {
    let (Ok(wide), Ok(high)) = (u16::try_from(size.0), u16::try_from(size.1)) else {
        return Err("the picture is too large".to_owned());
    };
    let mut writer = match encoder.codec() {
        Codec::H264 => Writer::h264(wide, high),
        Codec::Jpeg => Writer::jpeg(wide, high),
    };
    if let Some(header) = encoder.header() {
        writer.learn(&header);
    }
    Ok(Chosen {
        encoder,
        writer,
        size,
        given: 0,
        got: 0,
    })
}

impl Chosen {
    /// What the encoder gave for a picture (`given`): the frames to write, or why the recording
    /// fails. Falls back to Motion JPEG when [`switch_due`] says so, for the game's `shown`
    /// picture with `video`'s; the frames of the H.264 encoder are then left out.
    pub(super) fn frames(
        &mut self,
        given: Result<Vec<Sample>, String>,
        shown: (u32, u32),
        video: Video,
    ) -> Result<Vec<Sample>, String> {
        if self.encoder.codec() != Codec::H264 {
            return given;
        }
        self.given = self.given.saturating_add(1);
        if let Ok(frames) = &given {
            self.got += frames.len();
        }
        let error = given.as_ref().err().cloned();
        let started = self.writer.started();
        if !switch_due(started, self.given, self.got, video.fps, error.is_some()) {
            return given;
        }
        let why = error.unwrap_or_else(|| format!("no frame in {SILENT_SECONDS} seconds"));
        tracing::info!(
            "capture: Windows' H.264 encoder gave nothing ({why}): this screen recording is Motion JPEG"
        );
        *self = fallback(shown, video)?;
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames a second of the recordings checked.
    const FPS: u32 = 15;

    #[test]
    fn an_error_before_the_header_switches() {
        assert!(switch_due(false, 1, 0, FPS, true));
        assert!(switch_due(false, 40, 3, FPS, true));
    }

    #[test]
    fn three_seconds_of_silence_switch() {
        assert!(!switch_due(false, SILENT_SECONDS * FPS - 1, 0, FPS, false));
        assert!(switch_due(false, SILENT_SECONDS * FPS, 0, FPS, false));
        assert!(
            !switch_due(false, SILENT_SECONDS * FPS, 1, FPS, false),
            "it gave a frame"
        );
    }

    #[test]
    fn nothing_switches_once_the_header_is_out() {
        assert!(!switch_due(true, 1, 0, FPS, true));
        assert!(!switch_due(true, SILENT_SECONDS * FPS * 2, 0, FPS, false));
    }
}
