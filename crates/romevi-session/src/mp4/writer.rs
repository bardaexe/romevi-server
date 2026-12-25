// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's side: an encoder's access units in, the recording's parts out, each whole boxes
//! of at most [`PART_MAX`] bytes. The first part is the header, written at the first key frame
//! (frames before it cannot be decoded and are left out); then a fragment starts at every key
//! frame, when the next frame would not fit, and after a second.

use super::avc::{self, ParameterSets};
use super::fragment::{self, Ready};
use super::movie;
use crate::record::PART_MAX;
use crate::screen::TIMESCALE;

/// The most ticks one fragment holds: a second, so that a recording cut off loses little and
/// the server learns its length as it goes.
const FRAGMENT_TICKS: u64 = TIMESCALE as u64;

/// An access unit from the encoder: its Annex B bytes, and when it is shown, in ticks of
/// [`TIMESCALE`] from the recording's start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    pub stream: Vec<u8>,
    pub at: u64,
}

/// A frame too large for a part of its own: the recording cannot go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLarge;

/// A frame waiting for the next one, which says how long it lasts.
struct Pending {
    bytes: Vec<u8>,
    key: bool,
    at: u64,
}

/// A recording being written.
pub struct Writer {
    width: u16,
    height: u16,
    sets: ParameterSets,
    header_written: bool,
    pending: Option<Pending>,
    gathered: Vec<Ready>,
    gathered_bytes: usize,
    gathered_ticks: u64,
    /// When the gathered samples start, in ticks.
    start: u64,
    sequence: u32,
    out: Vec<Vec<u8>>,
}

impl Writer {
    /// A recording of a `width` by `height` picture.
    pub fn new(width: u16, height: u16) -> Self {
        Self {
            width,
            height,
            sets: ParameterSets::default(),
            header_written: false,
            pending: None,
            gathered: Vec::new(),
            gathered_bytes: 0,
            gathered_ticks: 0,
            start: 0,
            sequence: 1,
            out: Vec::new(),
        }
    }

    /// The encoder's parameter sets, from its own header (an Annex B byte stream), when it
    /// gives one before its first frame.
    pub fn learn(&mut self, header: &[u8]) {
        self.sets.learn(header);
    }

    /// The next access unit, in the order they are shown.
    pub fn push(&mut self, sample: Sample) -> Result<(), TooLarge> {
        self.sets.learn(&sample.stream);
        let (bytes, key) = avc::sample(&sample.stream);
        if bytes.is_empty() {
            return Ok(());
        }
        if bytes.len() + fragment::overhead(1) > PART_MAX {
            return Err(TooLarge);
        }
        if !self.header_written {
            let configuration = self.sets.configuration().filter(|_| key);
            let Some(configuration) = configuration else {
                return Ok(());
            };
            self.out
                .push(movie::header(self.width, self.height, &configuration));
            self.header_written = true;
        }
        if let Some(previous) = self.pending.take() {
            let duration = sample.at.saturating_sub(previous.at).max(1);
            self.gather(previous, u32::try_from(duration).unwrap_or(u32::MAX));
        }
        self.pending = Some(Pending {
            bytes,
            key,
            at: sample.at,
        });
        Ok(())
    }

    fn gather(&mut self, sample: Pending, duration: u32) {
        let fits =
            self.gathered_bytes + sample.bytes.len() + fragment::overhead(self.gathered.len() + 1)
                <= PART_MAX;
        if (sample.key || !fits) && !self.gathered.is_empty() {
            self.flush();
        }
        self.gathered_bytes += sample.bytes.len();
        self.gathered_ticks += u64::from(duration);
        self.gathered.push(Ready {
            bytes: sample.bytes,
            duration,
            key: sample.key,
        });
        if self.gathered_ticks >= FRAGMENT_TICKS {
            self.flush();
        }
    }

    fn flush(&mut self) {
        if self.gathered.is_empty() {
            return;
        }
        let samples = std::mem::take(&mut self.gathered);
        self.out
            .push(fragment::fragment(self.sequence, self.start, &samples));
        self.sequence += 1;
        self.start += self.gathered_ticks;
        self.gathered_bytes = 0;
        self.gathered_ticks = 0;
    }

    /// The parts written since the last call, oldest first.
    pub fn take(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.out)
    }

    /// The recording ends: its last frame lasts `last_ticks`, and the rest goes out.
    pub fn finish(mut self, last_ticks: u32) -> Vec<Vec<u8>> {
        if let Some(last) = self.pending.take() {
            self.gather(last, last_ticks.max(1));
        }
        self.flush();
        self.take()
    }
}
