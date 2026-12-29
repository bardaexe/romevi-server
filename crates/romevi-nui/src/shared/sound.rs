// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Sound on its way to a recording of the game: from the thread that has it to the recording's, in
//! the game itself or, for the pages', from the host to the game in memory they share ([`Memory`]).
//!
//! A [`Ring`] holds a few seconds of stereo and when each stretch of it was written, in microseconds of
//! [`crate::shm::clock`]. Whoever writes neither waits nor allocates: what does not fit, or comes
//! while another writes, is left out and counted. The host runs the servers' pages, so what lies in
//! shared memory is never trusted: a [`Reader`] keeps its own counts and passes over what cannot be.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

#[cfg(windows)]
mod memory;
#[cfg(windows)]
pub use memory::Memory;

/// The frames (a left and a right sample) a second.
pub const RATE: usize = 48_000;
/// The seconds a ring holds: on a PC the game keeps busy, whoever reads it may come late.
pub const SECONDS: usize = 4;
/// The frames a ring holds.
const FRAMES: usize = SECONDS * RATE;
/// The stretches a ring holds: Web Audio's, the shortest there are (128 frames at 44.1 kHz, 345 a second),
/// and room.
const STRETCHES: usize = SECONDS * 512;
/// The pages' sounds taken at once, a ring each.
pub const LANES: usize = 8;

/// Sound written at once.
#[repr(C)]
struct Stretch {
    at: AtomicU64,
    frames: AtomicU64,
}

/// One reader, and writers of which only one gets in at a time. The counts only grow. All zeros is
/// an empty one.
#[repr(C)]
pub struct Ring {
    /// Stretches written and read, and the frames in them.
    written: AtomicU64,
    read: AtomicU64,
    written_frames: AtomicU64,
    read_frames: AtomicU64,
    dropped: AtomicU64,
    writing: AtomicBool,
    stretches: [Stretch; STRETCHES],
    samples: [AtomicU32; FRAMES * 2],
}

/// The pages' rings, as they lie in the memory the game and the host share.
#[repr(C)]
pub struct Lanes {
    pub rings: [Ring; LANES],
}

/// The place of a stretch being written: silence, to add to.
pub struct Place<'a> {
    samples: &'a [AtomicU32; FRAMES * 2],
    first: usize,
    frames: usize,
}

impl Place<'_> {
    /// Add `left` and `right` to frame `frame` of the stretch.
    pub fn add(&mut self, frame: usize, [left, right]: [f32; 2]) {
        debug_assert!(frame < self.frames);
        for (sample, more) in pair(self.samples, self.first + frame).zip([left, right]) {
            let sum = f32::from_bits(sample.load(Ordering::Relaxed)) + more;
            sample.store(sum.to_bits(), Ordering::Relaxed);
        }
    }
}

/// The two samples of frame `frame`, wherever that lies in the ring.
fn pair(
    samples: &[AtomicU32; FRAMES * 2],
    frame: usize,
) -> impl Iterator<Item = &AtomicU32> + use<'_> {
    let at = frame % FRAMES * 2;
    samples[at..at + 2].iter()
}

impl Ring {
    /// An empty one.
    pub fn new() -> Box<Self> {
        let layout = std::alloc::Layout::new::<Self>();
        // SAFETY: memory of this type's own layout, all zeros, which is a value of its atomics; made in
        // place, as it is larger than a thread's stack should hold. The box owns it from here on.
        unsafe {
            let memory = std::alloc::alloc_zeroed(layout).cast::<Self>();
            if memory.is_null() {
                std::alloc::handle_alloc_error(layout);
            }
            Box::from_raw(memory)
        }
    }

    /// `frames` frames of sound at `at`, as `fill` adds them to silence; left out when there is no
    /// room or somebody else writes.
    pub fn write(&self, at: u64, frames: usize, fill: impl FnOnce(&mut Place)) {
        if self.writing.swap(true, Ordering::Acquire) {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let number = self.written.load(Ordering::Relaxed);
        let first = self.written_frames.load(Ordering::Relaxed);
        let waiting = number.wrapping_sub(self.read.load(Ordering::Acquire));
        let taken = first.wrapping_sub(self.read_frames.load(Ordering::Acquire));
        let room = (FRAMES as u64).saturating_sub(taken);
        if waiting < STRETCHES as u64 && frames as u64 <= room {
            let mut place = Place {
                samples: &self.samples,
                first: first as usize,
                frames,
            };
            for frame in 0..frames {
                pair(&self.samples, first as usize + frame)
                    .for_each(|sample| sample.store(0, Ordering::Relaxed));
            }
            fill(&mut place);
            let stretch = &self.stretches[number as usize % STRETCHES];
            stretch.at.store(at, Ordering::Relaxed);
            stretch.frames.store(frames as u64, Ordering::Relaxed);
            self.written_frames
                .store(first + frames as u64, Ordering::Relaxed);
            self.written.store(number + 1, Ordering::Release);
        } else {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
        self.writing.store(false, Ordering::Release);
    }

    /// `stereo`, left and right in turn, at `at`.
    pub fn write_stereo(&self, at: u64, stereo: &[f32]) {
        self.write(at, stereo.len() / 2, |place| {
            for (frame, pair) in stereo.as_chunks::<2>().0.iter().enumerate() {
                place.add(frame, *pair);
            }
        });
    }

    /// How many stretches were left out since the last time it was asked.
    pub fn dropped(&self) -> u64 {
        self.dropped.swap(0, Ordering::Relaxed)
    }
}

/// Where a ring's one reader is. Its counts are its own: those in the ring only tell the writers
/// where there is room.
#[derive(Clone, Copy, Debug)]
pub struct Reader {
    read: u64,
    frames: u64,
}

impl Reader {
    /// A reader of what `ring` is given from now on.
    pub fn new(ring: &Ring) -> Self {
        let mut reader = Self { read: 0, frames: 0 };
        reader.skip(ring);
        reader
    }

    /// Past everything written.
    fn skip(&mut self, ring: &Ring) {
        self.read = ring.written.load(Ordering::Acquire);
        self.frames = ring.written_frames.load(Ordering::Relaxed);
        self.tell(ring);
    }

    fn tell(&self, ring: &Ring) {
        ring.read_frames.store(self.frames, Ordering::Release);
        ring.read.store(self.read, Ordering::Release);
    }

    /// Everything written since the last time, oldest first, to `take`: when, and left and right in
    /// turn. What cannot be (more than a ring holds) is passed over.
    pub fn drain(&mut self, ring: &Ring, mut take: impl FnMut(u64, &[f32])) {
        let written = ring.written.load(Ordering::Acquire);
        if written.wrapping_sub(self.read) > STRETCHES as u64 {
            return self.skip(ring);
        }
        let mut stereo = Vec::new();
        let mut left = FRAMES as u64;
        while self.read != written {
            let stretch = &ring.stretches[self.read as usize % STRETCHES];
            let frames = stretch.frames.load(Ordering::Relaxed);
            // The ring's memory is shared: its stretches together are at most what it holds.
            let Some(after) = left.checked_sub(frames) else {
                return self.skip(ring);
            };
            left = after;
            stereo.clear();
            for frame in 0..frames {
                let at = self.frames.wrapping_add(frame) as usize;
                let samples = pair(&ring.samples, at);
                stereo.extend(samples.map(|one| f32::from_bits(one.load(Ordering::Relaxed))));
            }
            take(stretch.at.load(Ordering::Relaxed), &stereo);
            self.read = self.read.wrapping_add(1);
            self.frames = self.frames.wrapping_add(frames);
            self.tell(ring);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drained(reader: &mut Reader, ring: &Ring) -> Vec<(u64, Vec<f32>)> {
        let mut all = Vec::new();
        reader.drain(ring, |at, stereo| all.push((at, stereo.to_vec())));
        all
    }

    #[test]
    fn what_is_written_is_read_once_in_order_and_a_full_ring_leaves_out() {
        let ring = Ring::new();
        let mut reader = Reader::new(&ring);
        // Far more than a ring holds, read as it goes: it wraps.
        for round in 0..30u16 {
            for part in 0..5 {
                let number = round * 5 + part;
                let value = f32::from(number);
                ring.write_stereo(u64::from(number), &[value, -value].repeat(1000));
            }
            let got = drained(&mut reader, &ring);
            assert_eq!(got.len(), 5);
            for (part, (at, stereo)) in (0..).zip(&got) {
                let number = round * 5 + part;
                assert_eq!(*at, u64::from(number));
                let value = f32::from(number);
                assert_eq!(stereo[..], [value, -value].repeat(1000));
            }
        }
        assert_eq!(ring.dropped(), 0);
        // Half a second each: the third has no room.
        for _ in 0..3 {
            ring.write_stereo(0, &vec![0.5; FRAMES]);
        }
        assert_eq!(drained(&mut reader, &ring).len(), 2);
        assert_eq!((ring.dropped(), ring.dropped()), (1, 0));
        ring.write_stereo(0, &[0.5; 2]);
        let mut later = Reader::new(&ring);
        assert!(
            drained(&mut later, &ring).is_empty(),
            "only from its start on"
        );
    }

    #[test]
    fn a_stretch_starts_as_silence_and_what_is_added_sums() {
        let ring = Ring::new();
        let mut reader = Reader::new(&ring);
        for _ in 0..2 {
            ring.write(1, 2, |place| {
                place.add(1, [0.25, 0.0]);
                place.add(1, [0.25, 1.0]);
            });
        }
        for (_, stereo) in drained(&mut reader, &ring) {
            assert_eq!(stereo, [0.0, 0.0, 0.5, 1.0]);
        }
    }

    #[test]
    fn a_reader_beside_a_writer_gets_whole_stretches_in_order() {
        const PARTS: u16 = 20_000;
        let ring = Ring::new();
        let mut reader = Reader::new(&ring);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for part in 1..=PARTS {
                    ring.write_stereo(0, &[f32::from(part); 64]);
                }
            });
            let (mut last, mut whole) = (0.0, true);
            for _ in 0..PARTS {
                reader.drain(&ring, |_, stereo| {
                    whole &= stereo.iter().all(|sample| *sample == stereo[0]);
                    whole &= stereo[0] > last;
                    last = stereo[0];
                });
            }
            assert!(whole);
        });
    }

    #[test]
    fn counts_no_writer_would_leave_are_passed_over() {
        let ring = Ring::new();
        let mut reader = Reader::new(&ring);
        for written in [u64::MAX, 1 << 40, STRETCHES as u64 + 1] {
            ring.written.store(written, Ordering::Release);
            assert!(drained(&mut reader, &ring).is_empty(), "{written}");
        }
        // A stretch longer than the ring, and frames counted to the end of the numbers.
        let next = reader.read;
        ring.stretches[next as usize % STRETCHES]
            .frames
            .store(u64::MAX, Ordering::Relaxed);
        ring.written_frames.store(u64::MAX - 1, Ordering::Relaxed);
        ring.written.store(next + 1, Ordering::Release);
        assert!(drained(&mut reader, &ring).is_empty());
        ring.stretches[(next + 1) as usize % STRETCHES]
            .frames
            .store(4, Ordering::Relaxed);
        ring.written.store(next + 2, Ordering::Release);
        assert_eq!(drained(&mut reader, &ring).len(), 1);
    }

    #[test]
    fn stretches_that_say_more_together_than_a_ring_holds_are_passed_over() {
        let ring = Ring::new();
        let mut reader = Reader::new(&ring);
        for stretch in &ring.stretches[..3] {
            stretch.frames.store(FRAMES as u64, Ordering::Relaxed);
        }
        ring.written.store(3, Ordering::Release);
        assert_eq!(drained(&mut reader, &ring).len(), 1);
        assert_eq!(reader.read, 3);
        assert!(drained(&mut reader, &ring).is_empty());
    }
}
