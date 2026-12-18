// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How well a copy follows, for `framework.log`: how far off it was, how often it was put in
//! place, and how it was moved, summed over a few seconds and written as one line.

use std::time::{Duration, Instant};

/// How often a followed copy's line is written.
pub(super) const SUMMARY_EVERY: Duration = Duration::from_secs(5);
/// A copy put in place again within this is counted, not written on its own line.
pub(super) const SNAP_LINE_EVERY: Duration = Duration::from_secs(1);
/// The seconds a first frame of following is taken to last: one at sixty frames a second.
pub(super) const FIRST_FRAME: f32 = 1.0 / 60.0;

/// How a copy is moved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Put in place each frame, as before velocity pushes (`ROMEVI_VEHICLE_PLACEMENT=1`).
    #[default]
    Placed,
    /// Pushed by velocity on its wheels.
    Ground,
    /// A boat: pushed across, held by the water, anchored at rest.
    Boat,
    /// A helicopter or a plane: pushed on three axes, holding itself up.
    Air,
}

impl Mode {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Placed => "put in place each frame",
            Self::Ground => "pushed by velocity",
            Self::Boat => "pushed by velocity, as a boat",
            Self::Air => "flown on three axes",
        }
    }
}

/// What a copy's follow did since its last line.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Track {
    pub(crate) mode: Mode,
    since: Option<Instant>,
    frames: u32,
    off_sum: f32,
    off_most: f32,
    snaps: u32,
    brakes: u32,
    last_snap_line: Option<Instant>,
    last_frame: Option<Instant>,
}

/// One summary line's numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Summary {
    pub(crate) mode: Mode,
    pub(crate) frames: u32,
    pub(crate) off_mean: f32,
    pub(crate) off_most: f32,
    pub(crate) snaps: u32,
    /// How often its brake lights came on.
    pub(crate) brakes: u32,
}

impl Track {
    /// A frame of following in `mode`, `off` metres from where it should be: the summary when one
    /// is due at `now`, and whether the mode changed (written at once).
    pub(crate) fn note(&mut self, mode: Mode, off: f32, now: Instant) -> (Option<Summary>, bool) {
        let changed = self.since.is_none() || self.mode != mode;
        self.mode = mode;
        let since = *self.since.get_or_insert(now);
        self.frames += 1;
        if off.is_finite() {
            self.off_sum += off;
            self.off_most = self.off_most.max(off);
        }
        if now.saturating_duration_since(since) < SUMMARY_EVERY {
            return (None, changed);
        }
        let summary = Summary {
            mode,
            frames: self.frames,
            off_mean: self.off_sum / self.frames as f32,
            off_most: self.off_most,
            snaps: self.snaps,
            brakes: self.brakes,
        };
        (
            self.since,
            self.frames,
            self.off_sum,
            self.off_most,
            self.snaps,
            self.brakes,
        ) = (Some(now), 0, 0.0, 0.0, 0, 0);
        (Some(summary), changed)
    }

    /// The seconds since the last frame it was followed, at `now` ([`FIRST_FRAME`] the first
    /// time).
    pub(crate) fn frame_seconds(&mut self, now: Instant) -> f32 {
        let last = self.last_frame.replace(now);
        last.map_or(FIRST_FRAME, |at| {
            now.saturating_duration_since(at).as_secs_f32()
        })
    }

    /// Its brake lights came on.
    pub(crate) fn braked(&mut self) {
        self.brakes += 1;
    }

    /// The copy was put in place at `now`: whether that gets its own line.
    pub(crate) fn snapped(&mut self, now: Instant) -> bool {
        self.snaps += 1;
        let line = self
            .last_snap_line
            .is_none_or(|at| now.saturating_duration_since(at) >= SNAP_LINE_EVERY);
        if line {
            self.last_snap_line = Some(now);
        }
        line
    }
}
