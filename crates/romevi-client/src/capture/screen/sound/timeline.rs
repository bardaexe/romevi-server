// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The recording's sound on the picture's clock: each source's stretches are laid where they were
//! heard, one mix is made of them all, and what is old enough goes out in units of [`SOUND_UNIT`]
//! frames. Where nobody wrote it is silent, so the track has no gaps whatever the sources do. Counts
//! are frames of [`SOUND_RATE`] from the first picture on; nothing here reads a clock.

use std::collections::VecDeque;

use romevi_session::screen::{SOUND_RATE, SOUND_UNIT};

/// The most frames that wait to go out: all a ring holds, which come at once when the recording's thread was
/// late, and a second more.
const WINDOW: usize = (romevi_nui::sound::SECONDS + 1) * SOUND_RATE as usize;
/// Frames a millisecond.
pub(super) const MS: i64 = SOUND_RATE as i64 / 1000;
/// The title's passes the clock's word is taken from together: one alone comes a little early or
/// late.
const PASSES: usize = 32;
/// How far they may be off the clock together before they are laid by it again: the title missed
/// passes (silence that was heard), or two clocks ran apart.
const SLIPS: i64 = 15 * MS;
/// A single pass this far off is after a pause: a stream that ended, and another.
const PAUSE: i64 = 200 * MS;
/// How far a talker's or a page's next stretch may be off the clock and still follow the last one.
const FOLLOWS: i64 = 80 * MS;
/// Above this a sample is bent towards 1, which it never passes: loud scenes do not crackle.
const KNEE: f32 = 0.8;

/// How a source's stretches come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// All the time (the title's own sound).
    Steady,
    /// Now and then (a voice, a page).
    Loose,
}

/// Where a source is.
#[derive(Default)]
struct Cursor {
    /// Where its next stretch goes, if it follows the last.
    next: Option<i64>,
    /// How far its last passes were off the clock.
    off: VecDeque<i64>,
}

impl Cursor {
    /// Where a stretch the clock puts at `clock` goes.
    fn place(&mut self, kind: Kind, clock: i64) -> i64 {
        let Some(next) = self.next else {
            return clock;
        };
        let off = clock - next;
        match kind {
            Kind::Loose if off.abs() <= FOLLOWS => next,
            Kind::Steady if off.abs() <= PAUSE => next + self.slipped(off),
            _ => {
                self.off.clear();
                clock
            }
        }
    }

    /// How far the last [`PASSES`] passes, this one `off` the clock, are to be moved: nothing while
    /// their middle is near it.
    fn slipped(&mut self, off: i64) -> i64 {
        self.off.push_back(off);
        if self.off.len() < PASSES {
            return 0;
        }
        let mut sorted: Vec<i64> = self.off.iter().copied().collect();
        sorted.sort_unstable();
        let middle = sorted[PASSES / 2];
        self.off.pop_front();
        if middle.abs() <= SLIPS {
            return 0;
        }
        self.off.clear();
        middle
    }
}

/// The mix that waits to go out, and where each of `SOURCES` sources is.
pub(super) struct Timeline<const SOURCES: usize> {
    /// Left and right in turn, from `first` on.
    mix: VecDeque<f32>,
    /// The first frame that has not gone out.
    first: i64,
    cursors: [Cursor; SOURCES],
}

impl<const SOURCES: usize> Timeline<SOURCES> {
    pub(super) fn new() -> Self {
        Self {
            mix: VecDeque::with_capacity(WINDOW * 2),
            first: 0,
            cursors: std::array::from_fn(|_| Cursor::default()),
        }
    }

    /// `stereo` (left and right in turn) of source `source`, which the clock puts at `clock`. What
    /// lies before the frames that went out, or beyond the window, is left out.
    pub(super) fn put(&mut self, source: usize, kind: Kind, clock: i64, stereo: &[f32]) {
        let at = self.cursors[source].place(kind, clock);
        self.cursors[source].next = Some(at + (stereo.len() / 2) as i64);
        for (frame, pair) in (at..).zip(stereo.as_chunks::<2>().0) {
            let Ok(place) = usize::try_from(frame - self.first) else {
                continue;
            };
            if place >= WINDOW {
                break;
            }
            let place = place * 2;
            if self.mix.len() < place + 2 {
                self.mix.resize(place + 2, 0.0);
            }
            self.mix[place] += pair[0];
            self.mix[place + 1] += pair[1];
        }
    }

    /// The next unit, left and right in turn, if it ends by `until`.
    pub(super) fn take(&mut self, until: i64) -> Option<Vec<i16>> {
        let unit = i64::from(SOUND_UNIT);
        if self.first + unit > until {
            return None;
        }
        self.first += unit;
        let samples = (0..SOUND_UNIT * 2).map(|_| self.mix.pop_front().unwrap_or(0.0));
        Some(samples.map(sample).collect())
    }

    /// The same at the recording's end at `end`: the unit it lies in goes out too.
    pub(super) fn take_last(&mut self, end: i64) -> Option<Vec<i16>> {
        self.take(end + i64::from(SOUND_UNIT) - 1)
    }
}

/// A mixed sample as the encoder takes it.
fn sample(mixed: f32) -> i16 {
    let size = mixed.abs();
    let bent = if size <= KNEE {
        size
    } else {
        KNEE + (1.0 - KNEE) * ((size - KNEE) / (1.0 - KNEE)).tanh()
    };
    (bent.copysign(mixed) * f32::from(i16::MAX)) as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames a pass of the title's: 10 ms.
    const PASS: i64 = 10 * MS;
    const HALF: i16 = 16383;

    fn flat(frames: i64) -> Vec<f32> {
        vec![0.5; frames as usize * 2]
    }

    #[test]
    fn what_waited_while_the_thread_was_late_is_all_in_it() {
        let mut timeline = Timeline::<1>::new();
        let late = romevi_nui::sound::SECONDS as i64 * i64::from(SOUND_RATE);
        for pass in 0..late / PASS {
            timeline.put(0, Kind::Steady, pass * PASS, &flat(PASS));
        }
        let heard = left(&mut timeline, late);
        assert!(heard.len() as i64 > late - i64::from(SOUND_UNIT));
        assert!(heard.iter().all(|sample| *sample == HALF), "no hole");
    }

    /// The left side of every unit that ends by `until`.
    fn left<const SOURCES: usize>(timeline: &mut Timeline<SOURCES>, until: i64) -> Vec<i16> {
        let units = std::iter::from_fn(|| timeline.take(until));
        units.flat_map(|unit| unit.into_iter().step_by(2)).collect()
    }

    #[test]
    fn passes_that_come_unevenly_join_without_a_hole() {
        let mut timeline = Timeline::<1>::new();
        for pass in 0..100 {
            // Each up to 3 ms early or late, but the first.
            let uneven = if pass == 0 { 0 } else { pass * 5 % 7 - 3 };
            timeline.put(0, Kind::Steady, pass * PASS + uneven * MS, &flat(PASS));
        }
        let heard = left(&mut timeline, 100 * PASS);
        assert!(heard.len() > 90 * PASS as usize);
        assert!(heard.iter().all(|sample| *sample == HALF));
    }

    #[test]
    fn missed_passes_are_the_silence_that_was_heard_once_enough_agree() {
        let mut timeline = Timeline::<1>::new();
        let missed = 2 * PASS;
        for pass in 0..100 {
            let late = if pass < 10 { 0 } else { missed };
            timeline.put(0, Kind::Steady, pass * PASS + late, &flat(PASS));
        }
        let heard = left(&mut timeline, 100 * PASS);
        let silent: Vec<usize> = (0..heard.len()).filter(|at| heard[*at] == 0).collect();
        assert_eq!(silent.len(), missed as usize, "once, and all of it");
        // The first pass is what the others follow: 32 more were counted, most of them late.
        assert_eq!(silent[0], PASSES * PASS as usize);
    }

    #[test]
    fn a_new_stream_after_a_pause_is_laid_by_the_clock_at_once() {
        let mut timeline = Timeline::<1>::new();
        timeline.put(0, Kind::Steady, 0, &flat(PASS));
        timeline.put(0, Kind::Steady, 500 * MS, &flat(PASS));
        let heard = left(&mut timeline, 600 * MS);
        assert_eq!(heard[PASS as usize], 0);
        assert_eq!(heard[500 * MS as usize], HALF);
    }

    #[test]
    fn talk_joins_while_it_goes_on_and_starts_by_the_clock() {
        let mut timeline = Timeline::<2>::new();
        let frame = 40 * MS;
        for (clock, source) in [(1000, 0), (1000 + frame + 700, 0), (30_000, 0), (2000, 1)] {
            timeline.put(source, Kind::Loose, clock, &flat(frame));
        }
        let heard = left(&mut timeline, 40_000);
        assert_eq!((heard[999], heard[1000]), (0, HALF));
        let joined = 1000 + 2 * frame as usize;
        assert_eq!((heard[joined - 1], heard[joined]), (HALF, 0));
        assert_eq!((heard[29_999], heard[30_000]), (0, HALF));
        assert!(heard[2000] > HALF, "both at once");
    }

    #[test]
    fn nothing_goes_out_before_its_time_and_what_comes_too_late_is_left_out() {
        let mut timeline = Timeline::<1>::new();
        let unit = i64::from(SOUND_UNIT);
        assert_eq!(timeline.take(unit - 1), None);
        assert_eq!(timeline.take(unit), Some(vec![0; 2 * SOUND_UNIT as usize]));
        // Half of it lies before what went out.
        timeline.put(0, Kind::Loose, unit - 100, &flat(200));
        let heard = left(&mut timeline, 2 * unit);
        assert_eq!(heard.iter().filter(|sample| **sample == HALF).count(), 100);
        assert_eq!(timeline.take_last(2 * unit), None, "it ended there");
        assert!(timeline.take_last(2 * unit + 1).is_some());
        // Beyond the window nothing is kept.
        timeline.put(0, Kind::Loose, 100 * WINDOW as i64, &flat(10));
        assert!(timeline.mix.len() <= WINDOW * 2);
    }

    #[test]
    fn loud_sound_is_bent_and_never_wraps() {
        assert_eq!((sample(0.5), sample(-0.5)), (HALF, -HALF));
        let (loud, louder) = (sample(1.0), sample(3.0));
        assert!(HALF < loud && loud < louder && louder > 32_000);
        assert_eq!(sample(-3.0), -louder);
        assert_eq!(sample(f32::NAN), 0);
    }
}
