// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The flight recorder's memory: for each copy of another player (a stand-in) and each vehicle
//! copy this game puts in place, the last [`WINDOW`] of samples, at most one every
//! [`SAMPLE_EVERY`] (a snap always), in rings of a fixed size, for at most [`MAX_TRACKS`]
//! copies. Pure: the time is an argument.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

/// How far back the recorder reaches.
pub(crate) const WINDOW: Duration = Duration::from_secs(90);
/// The least time between two samples of one copy (a snap is kept whatever the time).
pub(crate) const SAMPLE_EVERY: Duration = Duration::from_millis(100);
/// The most samples kept of one copy: the window's worth at [`SAMPLE_EVERY`].
pub(crate) const SAMPLES_PER_TRACK: usize =
    (WINDOW.as_millis() / SAMPLE_EVERY.as_millis()) as usize;
/// The most copies followed at once; past it, the one heard of longest ago is let go.
pub(crate) const MAX_TRACKS: usize = 64;
/// How long after a snap the file it asks for is written, so it holds what followed.
pub(crate) const SNAP_AFTERMATH: Duration = Duration::from_secs(5);
/// The least time between two files that snaps asked for.
pub(crate) const SNAP_WRITES_EVERY: Duration = Duration::from_secs(60);

/// Whose samples: a player's stand-in (by player id) or a vehicle copy (by entity id).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Track {
    Player(u64),
    Vehicle(u32),
}

impl Track {
    /// The kind, as the file's `track` column says it.
    pub(crate) fn kind(self) -> &'static str {
        match self {
            Track::Player(_) => "player",
            Track::Vehicle(_) => "vehicle",
        }
    }

    /// The player's or the entity's id.
    pub(crate) fn id(self) -> u64 {
        match self {
            Track::Player(id) => id,
            Track::Vehicle(id) => u64::from(id),
        }
    }
}

/// One moment of a copy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sample {
    pub at: Instant,
    /// Where the session's playback wanted it, and its heading there (degrees).
    pub wanted: [f32; 3],
    pub heading: f32,
    /// Where the game had it; none when it was not read.
    pub actual: Option<[f32; 3]>,
    /// The way the game had it facing (degrees); none when it was not read.
    pub facing: Option<f32>,
    /// How old the newest sample of its player was, in the server's milliseconds.
    pub age: Option<f64>,
    /// What it was told, in a word.
    pub told: &'static str,
    /// It was moved by force, because it was too far from where it should be.
    pub snapped: bool,
}

/// Why a file is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reason {
    /// A copy snapped ([`SNAP_AFTERMATH`] before).
    Snap,
    /// The server asked (its console's `flightrecord`).
    Asked,
    /// The game leaves the server.
    SessionEnd,
}

impl Reason {
    /// The word in the file's name.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Reason::Snap => "snap",
            Reason::Asked => "asked",
            Reason::SessionEnd => "end",
        }
    }
}

/// Every copy's ring, and the writes the snaps asked for.
pub(crate) struct Recorder {
    tracks: BTreeMap<Track, VecDeque<Sample>>,
    /// When a snap's file is due.
    snap_due: Option<Instant>,
    /// When the last snap's file was written.
    snap_written: Option<Instant>,
}

impl Recorder {
    pub(crate) const fn new() -> Self {
        Self {
            tracks: BTreeMap::new(),
            snap_due: None,
            snap_written: None,
        }
    }

    /// Whether a sample of `track` is due at `now`: none yet, or the last one is
    /// [`SAMPLE_EVERY`] old.
    pub(crate) fn due(&self, track: Track, now: Instant) -> bool {
        self.tracks
            .get(&track)
            .and_then(VecDeque::back)
            .is_none_or(|last| now.saturating_duration_since(last.at) >= SAMPLE_EVERY)
    }

    /// Keep `sample` of `track` if one is due or it snapped; a snap asks for a file.
    pub(crate) fn record(&mut self, track: Track, sample: Sample) {
        if !sample.snapped && !self.due(track, sample.at) {
            return;
        }
        if sample.snapped && self.snap_due.is_none() {
            self.snap_due = Some(sample.at + SNAP_AFTERMATH);
        }
        if !self.tracks.contains_key(&track) && self.tracks.len() >= MAX_TRACKS {
            self.let_go_of_the_stalest();
        }
        let ring = self.tracks.entry(track).or_default();
        if ring.len() == SAMPLES_PER_TRACK {
            ring.pop_front();
        }
        ring.push_back(sample);
        self.forget_before(sample.at);
    }

    /// Whether a file a snap asked for is to be written at `now`: its aftermath has passed and
    /// the last such file is [`SNAP_WRITES_EVERY`] old (if not, it waits until then). Taking it
    /// clears it.
    pub(crate) fn take_snap_write(&mut self, now: Instant) -> bool {
        if self.snap_due.is_none_or(|due| now < due) {
            return false;
        }
        if let Some(last) = self.snap_written
            && now < last + SNAP_WRITES_EVERY
        {
            self.snap_due = Some(last + SNAP_WRITES_EVERY);
            return false;
        }
        self.snap_due = None;
        self.snap_written = Some(now);
        true
    }

    /// The samples of the last [`WINDOW`] before `now`, copy by copy, oldest first.
    pub(crate) fn rows(&self, now: Instant) -> Vec<(Track, Sample)> {
        self.tracks
            .iter()
            .flat_map(|(track, ring)| ring.iter().map(move |sample| (*track, *sample)))
            .filter(|(_, sample)| now.saturating_duration_since(sample.at) <= WINDOW)
            .collect()
    }

    /// How many copies are followed now.
    pub(crate) fn tracks(&self) -> usize {
        self.tracks.len()
    }

    /// Every copy's samples older than the window before `now` go, and the copies left empty.
    fn forget_before(&mut self, now: Instant) {
        self.tracks.retain(|_, ring| {
            while ring
                .front()
                .is_some_and(|first| now.saturating_duration_since(first.at) > WINDOW)
            {
                ring.pop_front();
            }
            !ring.is_empty()
        });
    }

    /// The copy whose newest sample is the oldest goes.
    fn let_go_of_the_stalest(&mut self) {
        let stalest = self
            .tracks
            .iter()
            .min_by_key(|(_, ring)| ring.back().map(|sample| sample.at))
            .map(|(track, _)| *track);
        if let Some(track) = stalest {
            self.tracks.remove(&track);
        }
    }
}
