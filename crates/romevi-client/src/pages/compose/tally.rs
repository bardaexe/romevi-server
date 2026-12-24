// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How many presented frames carried the player's own overlay while it was on the screen, for the
//! log: every one of them is meant to, a generator's too. A frame without it is the game showing
//! through for a moment.
//!
//! [`Tally`] is the counting itself and is given the time; the functions below feed the game's.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How often it is said while the overlay stays open.
const EVERY: Duration = Duration::from_secs(10);

/// The frame being presented.
#[derive(Clone, Copy, Default)]
struct Frame {
    /// The overlay belongs on it.
    wanted: bool,
    /// The overlay was drawn on it.
    drawn: bool,
    /// Frames of ours the graphics card had still to run when it came.
    behind: usize,
}

/// The frames presented since the overlay opened, or since it was last said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Said {
    pub(crate) with: u64,
    pub(crate) without: u64,
    /// The most frames of ours the graphics card had still to run when one came.
    pub(crate) behind: usize,
}

struct Tally {
    frame: Frame,
    count: Said,
    since: Option<Instant>,
}

impl Tally {
    const fn new() -> Self {
        Self {
            frame: Frame {
                wanted: false,
                drawn: false,
                behind: 0,
            },
            count: Said {
                with: 0,
                without: 0,
                behind: 0,
            },
            since: None,
        }
    }

    /// Another frame begins: the one before is counted. What there is to say: when the overlay is
    /// gone, and every [`EVERY`] while it stays.
    fn next(&mut self, now: Instant) -> Option<Said> {
        let frame = std::mem::take(&mut self.frame);
        if frame.wanted {
            match frame.drawn {
                true => self.count.with += 1,
                false => self.count.without += 1,
            }
            self.count.behind = self.count.behind.max(frame.behind);
            let since = *self.since.get_or_insert(now);
            if now.saturating_duration_since(since) < EVERY {
                return None;
            }
        }
        self.since = None;
        let said = std::mem::take(&mut self.count);
        (said != Said::default()).then_some(said)
    }
}

/// As [`behind`] said, until the frame it is of.
static BEHIND: AtomicUsize = AtomicUsize::new(0);
static TALLY: Mutex<Tally> = Mutex::new(Tally::new());

fn tally() -> MutexGuard<'static, Tally> {
    TALLY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Another frame is presented.
pub(super) fn next(now: Instant) {
    let said = tally().next(now);
    let Some(Said {
        with,
        without,
        behind,
    }) = said
    else {
        return;
    };
    let words = format!(
        "overlay: {} presented frames while it was on the screen: {with} with it, {without} \
         without it; at most {behind} of them still waited for the graphics card",
        with + without
    );
    match without {
        0 => tracing::info!("{words}"),
        _ => tracing::warn!("{words}"),
    }
}

/// The overlay belongs on this frame.
pub(super) fn wanted() {
    let mut tally = tally();
    tally.frame.wanted = true;
    tally.frame.behind = BEHIND.load(Ordering::Acquire);
}

/// The overlay was drawn on this frame.
pub(super) fn drawn() {
    tally().frame.drawn = true;
}

/// How many frames of ours the graphics card has still to run as the next one comes.
pub(crate) fn behind(frames: usize) {
    BEHIND.store(frames, Ordering::Release);
}

/// The count so far, for tests; it starts again.
#[cfg(test)]
pub(crate) fn taken() -> Said {
    let mut tally = tally();
    // The frame presented last is still open; a time before any other says nothing early.
    let last = tally.since.unwrap_or_else(Instant::now);
    let said = tally.next(last);
    tally.since = None;
    said.unwrap_or_else(|| std::mem::take(&mut tally.count))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(tally: &mut Tally, now: Instant, wanted: bool, drawn: bool) -> Option<Said> {
        let said = tally.next(now);
        tally.frame = Frame {
            wanted,
            drawn,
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
        };
        assert_eq!(frame(&mut tally, start, false, false), Some(said));
        assert_eq!(frame(&mut tally, start, false, false), None);
    }

    #[test]
    fn it_is_said_now_and_then_while_the_overlay_stays_open() {
        let start = Instant::now();
        let mut tally = Tally::new();
        frame(&mut tally, start, true, true);
        assert_eq!(frame(&mut tally, start, true, true), None);
        let said = frame(&mut tally, start + EVERY, true, true).unwrap();
        assert_eq!((said.with, said.without), (2, 0));
        assert_eq!(frame(&mut tally, start + EVERY, true, true), None);
    }
}
