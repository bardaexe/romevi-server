// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a script asks of a voice recording played to players (`VoicePlayback.Play`): who hears
//! it, how loud, through which effect. Plain values; the playbacks themselves are the voice
//! relay's (`net::voice`).

use romevi_session::datagram::voice::{DEFAULT_VOLUME, MAX_VOLUME};
use std::path::PathBuf;

/// The farthest a placed playback may carry, in metres.
pub(crate) const MAX_RANGE: f32 = 100.0;
/// How far a placed playback carries when the script names no range, in metres.
pub(crate) const DEFAULT_RANGE: f32 = 25.0;

/// Who hears a playback.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Audience {
    /// These players, wherever they are in the world, as on a channel.
    Players(Vec<u64>),
    /// Everyone within `range` metres of `at` in routing bucket `bucket`, placed there.
    Near {
        at: [f32; 3],
        range: f32,
        bucket: u32,
    },
}

/// A script's ask: the recording's file, who hears it, how loud (percent), through which effect,
/// and from how many seconds in.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Asked {
    pub resource: String,
    pub file: PathBuf,
    pub audience: Audience,
    pub volume: u8,
    pub effect: Option<String>,
    /// Whether a recording of a listener's game may hold it.
    pub recordable: bool,
    pub from_seconds: f64,
}

/// A script's volume in percent, kept within 0 and [`MAX_VOLUME`]; [`DEFAULT_VOLUME`] for none.
pub(crate) fn volume_of(asked: Option<i64>) -> u8 {
    asked.map_or(DEFAULT_VOLUME, |percent| {
        u8::try_from(percent.clamp(0, i64::from(MAX_VOLUME))).unwrap_or(MAX_VOLUME)
    })
}

/// The event that tells the resources a playback ended: its number and why (`finished`,
/// `stopped`, `missing`).
pub(crate) const PLAYBACK_ENDED: &str = "romevi:voicePlaybackEnded";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scripts_volume_is_kept_in_bounds() {
        assert_eq!(volume_of(Some(999)), MAX_VOLUME);
        assert_eq!(volume_of(Some(-5)), 0);
        assert_eq!(volume_of(None), DEFAULT_VOLUME);
    }
}
