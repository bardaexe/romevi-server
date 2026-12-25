// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The rules of resources' recordings of players, plain: what the owner allows, and whether a
//! recording may start or a part be kept. The sizes and counts are given; nothing here reads a
//! disk or a clock.

use romevi_session::record::VOICE_BYTES_PER_SECOND;
use romevi_session::screen::Video;

/// What the owner allows (`recordings_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    /// The bytes one resource keeps, every recording together; 0 turns recordings off.
    pub resource: u64,
    /// The bytes every resource keeps together.
    pub total: u64,
    /// The recordings under way on the whole server.
    pub at_once: usize,
    /// The most kbit/s a screen recording is encoded at.
    pub screen_kbps: u32,
}

/// What is under way and kept now, as a rule weighs it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Use {
    /// The bytes the resource keeps.
    pub resource: u64,
    /// The bytes every resource keeps.
    pub total: u64,
    /// The recordings under way on the server.
    pub under_way: usize,
    /// Whether this player is being recorded already in this kind.
    pub player_busy: bool,
}

/// Recordings are off on this server.
pub(crate) const OFF: &str = "recordings are off on this server (recordings_max_resource_mb 0)";
/// As many recordings as the owner allows are under way.
pub(crate) const BUSY: &str = "as many recordings as the server allows are under way";
/// The player is recorded in this kind already.
pub(crate) const PLAYER_BUSY: &str = "this player is being recorded already";
/// No room is left.
pub(crate) const FULL: &str = "the recordings' room on this server is full";

/// Whether a recording may start, given what is in use: why not, if not.
pub(crate) fn may_start(limits: &Limits, used: &Use) -> Result<(), &'static str> {
    if limits.resource == 0 {
        return Err(OFF);
    }
    if used.player_busy {
        return Err(PLAYER_BUSY);
    }
    if used.under_way >= limits.at_once {
        return Err(BUSY);
    }
    if used.resource >= limits.resource || used.total >= limits.total {
        return Err(FULL);
    }
    Ok(())
}

/// Whether a part of `bytes` may be kept: false when it would pass a limit (the recording ends,
/// `full`, and what was kept stays a valid file).
pub(crate) fn may_keep(limits: &Limits, used: &Use, bytes: u64) -> bool {
    used.resource.saturating_add(bytes) <= limits.resource
        && used.total.saturating_add(bytes) <= limits.total
}

/// A screen recording's picture as the server orders it: the bitrate the script asked for,
/// lowered to what the owner allows.
pub(crate) fn screen_video(limits: &Limits, asked: Video) -> Video {
    Video {
        kbps: asked.kbps.min(limits.screen_kbps),
        ..asked
    }
    .clamped()
}

/// The most bytes a second a player's capture stream is read at, for their recordings under
/// way (`Some` picture for a screen recording, none for a voice one): what they may come at
/// together, and never less than a voice recording's, for the last parts of one that ended.
pub(crate) fn read_rate(recordings: impl IntoIterator<Item = Option<Video>>) -> u64 {
    let together: u64 = recordings
        .into_iter()
        .map(|video| video.map_or(VOICE_BYTES_PER_SECOND, |video| video.bytes_per_second()))
        .sum();
    together.max(VOICE_BYTES_PER_SECOND)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        resource: 100,
        total: 150,
        at_once: 2,
        screen_kbps: 1500,
    };

    #[test]
    fn a_recording_starts_only_within_the_owners_limits() {
        assert_eq!(may_start(&LIMITS, &Use::default()), Ok(()));
        let off = Limits {
            resource: 0,
            ..LIMITS
        };
        assert_eq!(may_start(&off, &Use::default()), Err(OFF));
        let busy = Use {
            under_way: 2,
            ..Use::default()
        };
        assert_eq!(may_start(&LIMITS, &busy), Err(BUSY));
        let player = Use {
            player_busy: true,
            ..Use::default()
        };
        assert_eq!(may_start(&LIMITS, &player), Err(PLAYER_BUSY));
        let full = Use {
            resource: 100,
            ..Use::default()
        };
        assert_eq!(may_start(&LIMITS, &full), Err(FULL));
        let everyone = Use {
            total: 150,
            ..Use::default()
        };
        assert_eq!(may_start(&LIMITS, &everyone), Err(FULL));
    }

    #[test]
    fn a_part_is_kept_only_while_it_fits() {
        let used = Use {
            resource: 90,
            total: 90,
            ..Use::default()
        };
        assert!(may_keep(&LIMITS, &used, 10));
        assert!(!may_keep(&LIMITS, &used, 11), "the resource's room");
        let others = Use {
            resource: 10,
            total: 145,
            ..Use::default()
        };
        assert!(!may_keep(&LIMITS, &others, 10), "everyone's room");
    }

    #[test]
    fn a_screen_recordings_bitrate_is_the_owners_at_most() {
        let asked = Video {
            kbps: 3000,
            ..Video::default()
        };
        assert_eq!(screen_video(&LIMITS, asked).kbps, 1500);
        assert_eq!(screen_video(&LIMITS, Video::default()).kbps, 800);
        let low = Limits {
            screen_kbps: 50,
            ..LIMITS
        };
        assert_eq!(
            screen_video(&low, Video::default()).kbps,
            200,
            "never below the least"
        );
    }

    #[test]
    fn a_stream_is_read_as_fast_as_its_recordings_may_come_together() {
        assert_eq!(read_rate([]), VOICE_BYTES_PER_SECOND);
        assert_eq!(read_rate([None]), VOICE_BYTES_PER_SECOND);
        let screen = Video::default();
        assert_eq!(read_rate([Some(screen)]), 150_000);
        assert_eq!(
            read_rate([Some(screen), None]),
            150_000 + VOICE_BYTES_PER_SECOND
        );
    }
}
