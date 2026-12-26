// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's side: an encoder's access units in, the recording's parts out, each whole boxes
//! of at most [`PART_MAX`] bytes. The first part is the header, written at the first key frame
//! (frames before it cannot be decoded and are left out); then a fragment starts at every key
//! frame, when the next frame would not fit, and after a second. The sound that is there by then
//! goes with it.

use super::avc::{self, ParameterSets};
use super::fragment::{self, Ready, Run};
use super::sound::{self, AacConfig};
use super::{PICTURE, SOUND, movie};
use crate::record::PART_MAX;
use crate::screen::{SOUND_RATE, SOUND_UNIT, TIMESCALE};

/// The most ticks one fragment holds: a second, so that a recording cut off loses little and
/// the server learns its length as it goes.
const FRAGMENT_TICKS: u64 = TIMESCALE as u64;
/// The most units of sound that wait for a picture: two seconds of them go out alone, as when the
/// game draws nothing.
const SOUND_WAITS: usize = 2 * (SOUND_RATE / SOUND_UNIT) as usize;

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
    /// The sound's track, for a recording with sound, and its units that wait to be written.
    sound: Option<AacConfig>,
    units: Vec<Ready>,
    units_bytes: usize,
    /// The units of sound written.
    units_written: usize,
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
            sound: None,
            units: Vec::new(),
            units_bytes: 0,
            units_written: 0,
            sequence: 1,
            out: Vec::new(),
        }
    }

    /// The same with a track for the sound `config` describes. Its first unit is heard as the first
    /// frame is shown ([`Self::push_sound`]).
    pub fn with_sound(width: u16, height: u16, config: AacConfig) -> Self {
        Self {
            sound: Some(config),
            ..Self::new(width, height)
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
        if bytes.len() + fragment::overhead(&[1]) > PART_MAX {
            return Err(TooLarge);
        }
        if !self.header_written {
            let configuration = self.sets.configuration().filter(|_| key);
            let Some(configuration) = configuration else {
                return Ok(());
            };
            let header = movie::header(self.width, self.height, &configuration, self.sound);
            self.out.push(header);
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

    /// The next unit of sound ([`SOUND_UNIT`] samples), each right after the one before. A recording
    /// without a track for it leaves it out.
    pub fn push_sound(&mut self, unit: Vec<u8>) -> Result<(), TooLarge> {
        if self.sound.is_none() || unit.is_empty() {
            return Ok(());
        }
        if unit.len() + fragment::overhead(&[1]) > PART_MAX {
            return Err(TooLarge);
        }
        let alone = self.units_bytes + unit.len() + fragment::overhead(&[self.units.len() + 1]);
        if alone > PART_MAX {
            self.flush_sound();
        }
        self.units_bytes += unit.len();
        self.units.push(Ready {
            bytes: unit,
            duration: SOUND_UNIT,
            key: true,
        });
        if self.units.len() >= SOUND_WAITS {
            self.flush_sound();
        }
        Ok(())
    }

    fn gather(&mut self, sample: Pending, duration: u32) {
        let fits = self.gathered_bytes
            + sample.bytes.len()
            + fragment::overhead(&[self.gathered.len() + 1])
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

    /// The gathered frames go out, and the sound with them where both fit one part.
    fn flush(&mut self) {
        if self.gathered.is_empty() {
            return;
        }
        let together = self.gathered_bytes
            + self.units_bytes
            + fragment::overhead(&[self.gathered.len(), self.units.len()]);
        if together > PART_MAX {
            self.flush_sound();
        }
        let samples = std::mem::take(&mut self.gathered);
        let units = self.take_units();
        let mut runs = vec![Run {
            track: PICTURE,
            start: self.start,
            samples: &samples,
        }];
        runs.extend(units.as_ref().map(|(start, units)| Run {
            track: SOUND,
            start: *start,
            samples: units,
        }));
        self.write(&runs);
        self.start += self.gathered_ticks;
        self.gathered_bytes = 0;
        self.gathered_ticks = 0;
    }

    /// The sound that waits goes out alone. Before the header it stays: nothing goes ahead of that.
    fn flush_sound(&mut self) {
        if !self.header_written {
            return;
        }
        if let Some((start, units)) = self.take_units() {
            self.write(&[Run {
                track: SOUND,
                start,
                samples: &units,
            }]);
        }
    }

    /// The sound that waits, and when it starts in its track's ticks; none when there is none.
    fn take_units(&mut self) -> Option<(u64, Vec<Ready>)> {
        if self.units.is_empty() {
            return None;
        }
        let units = std::mem::take(&mut self.units);
        let start = sound::ticks(self.units_written);
        self.units_written += units.len();
        self.units_bytes = 0;
        Some((start, units))
    }

    fn write(&mut self, runs: &[Run]) {
        self.out.push(fragment::fragment(self.sequence, runs));
        self.sequence += 1;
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
        self.flush_sound();
        self.take()
    }
}
