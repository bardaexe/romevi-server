// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How many presented frames carried the pages, and the player's own overlay, while they were on the
//! screen, for the log: every one of them is meant to, a generator's too (a frame without is the game
//! showing through for a moment). And how smooth they were: how many new pictures came, and how old
//! the one shown was while something on it moved.
//!
//! [`Tally`] is the counting itself and is given the time; the functions below feed the game's.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::device::Texture;

/// It is said this often at most.
const EVERY: Duration = Duration::from_secs(60);

/// What is counted, each for itself.
#[derive(Clone, Copy)]
pub(super) enum What {
    Overlay,
    Pages,
}

/// The picture a frame shows.
#[derive(Clone, Copy, Debug)]
pub(super) struct Seen {
    sequence: u64,
    /// How long ago its host began it; none when it did not say.
    age: Option<Duration>,
    /// Something on it moves: only then is an older one worse.
    moves: bool,
}

impl Seen {
    /// The picture `held`, on which something `moves` or not, as it is now.
    pub(super) fn of(held: &Texture, moves: bool) -> Self {
        let age = romevi_nui::shm::clock().saturating_sub(held.begun);
        Self {
            sequence: held.sequence,
            age: (held.begun != 0).then_some(Duration::from_micros(age)),
            moves,
        }
    }
}

/// The frame being presented.
#[derive(Clone, Copy, Default)]
struct Frame {
    /// It belongs on it.
    wanted: bool,
    /// It was drawn on it.
    drawn: bool,
    seen: Option<Seen>,
    /// Frames of ours the graphics card had still to run when it came.
    behind: usize,
}

/// The frames presented since it was last said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Said {
    pub(crate) with: u64,
    pub(crate) without: u64,
    /// The most frames of ours the graphics card had still to run when one came.
    pub(crate) behind: usize,
    /// Pictures shown for the first time.
    pub(crate) pictures: u64,
    /// Of those, the ones that came while something moved: how many, how old they were in all when
    /// they were first shown, and the oldest.
    moving: u32,
    ages: Duration,
    oldest: Duration,
}

impl Said {
    const NOTHING: Self = Self {
        with: 0,
        without: 0,
        behind: 0,
        pictures: 0,
        moving: 0,
        ages: Duration::ZERO,
        oldest: Duration::ZERO,
    };

    fn words(&self, name: &str) -> String {
        let Self {
            with,
            without,
            behind,
            pictures,
            moving,
            ..
        } = self;
        let mut words = format!(
            "{name}: {} presented frames while on the screen: {with} with it, {without} without \
             it; at most {behind} of them still waited for the graphics card; {pictures} new \
             pictures",
            with + without
        );
        if *moving > 0 {
            let milliseconds = |time: Duration| time.as_secs_f64() * 1000.0;
            words += &format!(
                "; the {moving} that came while something moved were {:.1} ms old on average when \
                 first shown, {:.1} at most",
                milliseconds(self.ages / *moving),
                milliseconds(self.oldest)
            );
        }
        words
    }
}

struct Tally {
    frame: Frame,
    count: Said,
    /// The first frame counted, and when it was last said.
    since: Option<Instant>,
    said: Option<Instant>,
    /// The last picture shown.
    sequence: u64,
}

impl Tally {
    const fn new() -> Self {
        Self {
            frame: Frame {
                wanted: false,
                drawn: false,
                seen: None,
                behind: 0,
            },
            count: Said::NOTHING,
            since: None,
            said: None,
            sequence: 0,
        }
    }

    /// Another frame begins: the one before is counted. What there is to say: when it has gone from
    /// the screen or stayed for [`EVERY`], and not sooner than that after the last time.
    fn next(&mut self, now: Instant) -> Option<Said> {
        let frame = std::mem::take(&mut self.frame);
        if frame.wanted {
            self.count(&frame);
            self.since.get_or_insert(now);
        }
        let since = self.since?;
        let long = |at: Instant| now.saturating_duration_since(at) >= EVERY;
        let due = (!frame.wanted || long(since)) && self.said.is_none_or(long);
        due.then(|| {
            (self.since, self.said) = (None, Some(now));
            std::mem::take(&mut self.count)
        })
    }

    fn count(&mut self, frame: &Frame) {
        let count = &mut self.count;
        match frame.drawn {
            true => count.with += 1,
            false => count.without += 1,
        }
        count.behind = count.behind.max(frame.behind);
        let Some(seen) = frame.seen else { return };
        // Only a picture's first frame counts: one that stays because nothing changes is not late,
        // though its page may still ask for frames.
        if std::mem::replace(&mut self.sequence, seen.sequence) == seen.sequence {
            return;
        }
        count.pictures += 1;
        if let Some(age) = seen.age.filter(|_| seen.moves) {
            count.moving += 1;
            count.ages += age;
            count.oldest = count.oldest.max(age);
        }
    }
}

/// As [`behind`] said, until the frame it is of.
static BEHIND: AtomicUsize = AtomicUsize::new(0);
static OVERLAY: Mutex<Tally> = Mutex::new(Tally::new());
static PAGES: Mutex<Tally> = Mutex::new(Tally::new());

fn tally(what: What) -> MutexGuard<'static, Tally> {
    let tally = match what {
        What::Overlay => &OVERLAY,
        What::Pages => &PAGES,
    };
    tally.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Another frame is presented.
pub(super) fn next(now: Instant) {
    for (what, name) in [(What::Overlay, "overlay"), (What::Pages, "pages (NUI)")] {
        let said = tally(what).next(now);
        match said {
            Some(said) if said.without > 0 => tracing::warn!("{}", said.words(name)),
            Some(said) => tracing::info!("{}", said.words(name)),
            None => {}
        }
    }
}

/// `what` belongs on this frame.
pub(super) fn wanted(what: What) {
    let mut tally = tally(what);
    tally.frame.wanted = true;
    tally.frame.behind = BEHIND.load(Ordering::Acquire);
}

/// `what` was drawn on this frame, and shows the picture `seen`.
pub(super) fn drawn(what: What, seen: Option<Seen>) {
    let mut tally = tally(what);
    (tally.frame.drawn, tally.frame.seen) = (true, seen);
}

/// How many frames of ours the graphics card has still to run as the next one comes.
pub(crate) fn behind(frames: usize) {
    BEHIND.store(frames, Ordering::Release);
}

/// The overlay's count so far, for tests; it starts again.
#[cfg(test)]
pub(crate) fn taken() -> Said {
    let mut tally = tally(What::Overlay);
    let frame = std::mem::take(&mut tally.frame);
    if frame.wanted {
        tally.count(&frame);
    }
    // Another test's host counts its pictures from the beginning again.
    (tally.since, tally.said, tally.sequence) = (None, None, 0);
    std::mem::take(&mut tally.count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(tally: &mut Tally, now: Instant, wanted: bool, drawn: bool) -> Option<Said> {
        let said = tally.next(now);
        tally.frame = Frame {
            wanted,
            drawn,
            seen: None,
            behind: 4,
        };
        said
    }

    #[test]
    fn a_frame_without_the_overlay_is_told_from_one_that_needs_none() {
        let start = Instant::now();
        let mut tally = Tally::new();
        assert_eq!(frame(&mut tally, start, false, false), None);
        assert_eq!(frame(&mut tally, start, true, true), None);
        assert_eq!(frame(&mut tally, start, true, false), None);
        assert_eq!(frame(&mut tally, start, true, true), None);
        // Closed: said once, with the first frame after the last it was on.
        assert_eq!(frame(&mut tally, start, false, false), None);
        let said = Said {
            with: 2,
            without: 1,
            behind: 4,
            ..Said::NOTHING
        };
        assert_eq!(frame(&mut tally, start, false, false), Some(said));
        assert_eq!(frame(&mut tally, start, false, false), None);
    }

    #[test]
    fn it_is_said_once_a_minute_at_most_and_no_frame_is_forgotten() {
        let start = Instant::now();
        let mut tally = Tally::new();
        frame(&mut tally, start, true, true);
        assert_eq!(frame(&mut tally, start, true, true), None);
        let said = frame(&mut tally, start + EVERY, true, true).unwrap();
        assert_eq!((said.with, said.without), (2, 0));
        // Closed and opened again soon after: later.
        let soon = start + EVERY + Duration::from_secs(5);
        assert_eq!(frame(&mut tally, soon, false, false), None);
        assert_eq!(frame(&mut tally, soon, true, true), None);
        assert_eq!(frame(&mut tally, soon, false, false), None);
        assert_eq!(frame(&mut tally, soon, false, false), None);
        let said = frame(&mut tally, start + EVERY * 2, false, false).unwrap();
        assert_eq!(said.with, 2);
        assert_eq!(frame(&mut tally, start + EVERY * 4, false, false), None);
    }

    #[test]
    fn new_pictures_are_counted_and_their_age_only_while_something_moves() {
        let start = Instant::now();
        let mut tally = Tally::new();
        let shown = [
            (2, 10, true),
            (2, 41_000, true),
            (4, 12, true),
            (6, 900, false),
        ];
        for (sequence, age, moves) in shown {
            assert_eq!(tally.next(start), None);
            tally.frame = Frame {
                wanted: true,
                drawn: true,
                seen: Some(Seen {
                    sequence,
                    age: Some(Duration::from_millis(age)),
                    moves,
                }),
                behind: 0,
            };
        }
        assert_eq!(tally.next(start), None);
        let said = tally.next(start).unwrap();
        assert_eq!((said.with, said.pictures, said.moving), (4, 3, 2));
        assert_eq!(said.oldest, Duration::from_millis(12));
        let words = said.words("overlay");
        assert!(
            words.ends_with(
                "3 new pictures; the 2 that came while something moved were 11.0 ms old on average \
                 when first shown, 12.0 at most"
            ),
            "{words}"
        );
    }
}
