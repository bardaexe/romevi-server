// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which encoder a screen recording uses ([`super::job`]): Windows' H.264 encoder when it proves
//! itself, else the game's own Motion JPEG ([`super::encoder::jpeg`]), at a width its budget affords
//! ([`super::budget::fallback_width`]). It is chosen before the recording starts, and stays.

use romevi_session::screen::Video;

use super::encoder::{self, Make, VideoEncoder};
use super::{budget, convert};

/// The encoder for a recording of the game's `shown` picture with `video`'s, and the size of its
/// pictures: the one `make` gives, or the game's own when it gives none.
pub(super) fn choose(
    make: Make,
    shown: (u32, u32),
    video: Video,
) -> (Box<dyn VideoEncoder>, (u32, u32)) {
    let (width, height) = convert::recorded_size(shown.0, shown.1, video.width);
    match make(width, height, video) {
        Ok(encoder) => (encoder, (width, height)),
        Err(why) => {
            tracing::info!(
                "capture: no H.264 encoder that works on this PC ({why}): this recording's picture is Motion JPEG"
            );
            let most = budget::fallback_width(shown, video.width, video.kbps);
            let (width, height) = convert::recorded_size(shown.0, shown.1, most);
            (encoder::jpeg(width, height, video), (width, height))
        }
    }
}
