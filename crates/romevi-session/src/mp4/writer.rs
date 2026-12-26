// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's side: an encoder's frames in, the recording's parts out, each whole boxes of at
//! most [`PART_MAX`] bytes. The first part is the header, written at the first key frame
//! (frames before it cannot be decoded and are left out); then a fragment starts when the next
//! frame would not fit, after a second, and in H.264 at every key frame (in Motion JPEG every
//! frame is a key frame, so that would make a fragment a frame).

use super::avc::{self, ParameterSets};
use super::fragment::{self, Ready};
use super::movie::{self, Entry};
use super::{Codec, jpeg};
use crate::record::PART_MAX;
use crate::screen::TIMESCALE;

/// The most ticks one fragment holds: a second, so that a recording cut off loses little and
/// the server learns its length as it goes.
const FRAGMENT_TICKS: u64 = TIMESCALE as u64;

/// A frame from the encoder: an H.264 access unit's Annex B bytes or a whole JPEG picture, and
/// when it is shown, in ticks of [`TIMESCALE`] from the recording's start.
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
    codec: Codec,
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
    /// An H.264 recording of a `width` by `height` picture.
    pub fn h264(width: u16, height: u16) -> Self {
        Self::of(Codec::H264, width, height)
    }

    /// A Motion JPEG recording of a `width` by `height` picture.
    pub fn jpeg(width: u16, height: u16) -> Self {
        Self::of(Codec::Jpeg, width, height)
    }

    fn of(codec: Codec, width: u16, height: u16) -> Self {
        Self {
            codec,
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

    /// The codec it writes.
    pub fn codec(&self) -> Codec {
        self.codec
    }

    /// Whether its header went out: from then on its codec and size are fixed.
    pub fn started(&self) -> bool {
        self.header_written
    }

    /// The encoder's parameter sets, from its own header (an Annex B byte stream), when it
    /// gives one before its first frame.
    pub fn learn(&mut self, header: &[u8]) {
        self.sets.learn(header);
    }

    /// The next frame, in the order they are shown. In Motion JPEG, one that is not a whole
    /// JPEG picture is left out.
    pub fn push(&mut self, sample: Sample) -> Result<(), TooLarge> {
        let (bytes, key) = match self.codec {
            Codec::H264 => {
                self.sets.learn(&sample.stream);
                avc::sample(&sample.stream)
            }
            Codec::Jpeg if jpeg::whole(&sample.stream) => (sample.stream, true),
            Codec::Jpeg => (Vec::new(), true),
        };
        if bytes.is_empty() {
            return Ok(());
        }
        if bytes.len() + fragment::overhead(1) > PART_MAX {
            return Err(TooLarge);
        }
        if !self.header_written && !self.write_header(key) {
            return Ok(());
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

    /// Writes the header before a frame that is a key frame or not (`key`): false when it cannot
    /// be written yet (H.264 before a key frame and its parameter sets).
    fn write_header(&mut self, key: bool) -> bool {
        let header = match self.codec {
            Codec::H264 => {
                let configuration = self.sets.configuration().filter(|_| key);
                let Some(configuration) = configuration else {
                    return false;
                };
                movie::header(self.width, self.height, Entry::Avc(&configuration))
            }
            Codec::Jpeg => movie::header(self.width, self.height, Entry::Jpeg),
        };
        self.out.push(header);
        self.header_written = true;
        true
    }

    fn gather(&mut self, sample: Pending, duration: u32) {
        let fits =
            self.gathered_bytes + sample.bytes.len() + fragment::overhead(self.gathered.len() + 1)
                <= PART_MAX;
        let starts_fragment = sample.key && self.codec == Codec::H264;
        if (starts_fragment || !fits) && !self.gathered.is_empty() {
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
