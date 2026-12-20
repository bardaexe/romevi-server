// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages' numbers in the game (`ROMEVI_NUI_STATS=1`, the switch that also has the host say
//! its own): input polls, presents, pictures uploaded and how long each upload took, copies
//! lost, how long the pages' callbacks waited to reach the server and to be answered, and the
//! processor time the host used. One line goes to the log every [`EVERY`]. Nothing is counted
//! without the switch.
//!
//! [`Window`] is the counting itself, fed durations and counts and given the time: it never
//! reads the clock. The functions below feed the one window of the game.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How often the numbers are logged, and over how long they are counted.
pub(crate) const EVERY: Duration = Duration::from_secs(5);

/// The most callbacks followed at once: one never answered is let go when this many more came.
const CALLBACKS_FOLLOWED: usize = 256;

/// How many, how long in all and the longest of something timed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Measure {
    count: u64,
    total: Duration,
    longest: Duration,
}

impl Measure {
    pub(crate) fn add(&mut self, time: Duration) {
        self.count += 1;
        self.total += time;
        self.longest = self.longest.max(time);
    }

    /// `average/longest` in milliseconds, or `-` when nothing was timed.
    fn milliseconds(&self) -> String {
        if self.count == 0 {
            return "-".to_owned();
        }
        let average = self.total / u32::try_from(self.count).unwrap_or(u32::MAX);
        format!(
            "{:.1}/{:.1}",
            average.as_secs_f64() * 1000.0,
            self.longest.as_secs_f64() * 1000.0
        )
    }
}

/// The numbers of one window of [`EVERY`].
#[derive(Debug, Default)]
pub(crate) struct Window {
    /// When it started; `None` until the first number.
    since: Option<Instant>,
    polls: u64,
    presents: u64,
    uploads: Measure,
    lost: u64,
    to_server: Measure,
    answered: Measure,
    /// The host's processor time at the window's start and now, and its share.
    host: Option<(Duration, Duration, f32)>,
    /// When each callback followed was heard, and whether it reached the server.
    callbacks: BTreeMap<u64, (Instant, bool)>,
}

impl Window {
    /// The game's input poll ran.
    pub(crate) fn polled(&mut self, now: Instant) {
        self.start(now);
        self.polls += 1;
    }

    /// The game presented a frame.
    pub(crate) fn presented(&mut self, now: Instant) {
        self.start(now);
        self.presents += 1;
    }

    /// A picture was put into the frame's texture (`taken`) or was written over while it was
    /// copied (lost); the copy took `time`.
    pub(crate) fn uploaded(&mut self, now: Instant, time: Duration, taken: bool) {
        self.start(now);
        if taken {
            self.uploads.add(time);
        } else {
            self.lost += 1;
        }
    }

    /// A page made callback `id`.
    pub(crate) fn heard(&mut self, now: Instant, id: u64) {
        self.start(now);
        if self.callbacks.len() >= CALLBACKS_FOLLOWED
            && let Some(oldest) = self
                .callbacks
                .iter()
                .min_by_key(|(_, (heard, _))| *heard)
                .map(|(id, _)| *id)
        {
            self.callbacks.remove(&oldest);
        }
        self.callbacks.insert(id, (now, false));
    }

    /// Callback `id` went to the server.
    pub(crate) fn pushed(&mut self, now: Instant, id: u64) {
        if let Some((heard, pushed)) = self.callbacks.get_mut(&id)
            && !*pushed
        {
            *pushed = true;
            self.to_server.add(now.saturating_duration_since(*heard));
        }
    }

    /// Callback `id` was answered (by the server, by code in this game, or failed).
    pub(crate) fn answered(&mut self, now: Instant, id: u64) {
        if let Some((heard, _)) = self.callbacks.remove(&id) {
            self.answered.add(now.saturating_duration_since(heard));
        }
    }

    /// The host has used `time` of the processor since it started, and may use `allowed`
    /// processors' worth. A new host (less than before) starts its count again.
    pub(crate) fn host(&mut self, now: Instant, time: Duration, allowed: f32) {
        self.start(now);
        self.host = Some(match self.host {
            Some((first, last, _)) if time >= last => (first, time, allowed),
            _ => (time, time, allowed),
        });
    }

    fn start(&mut self, now: Instant) {
        self.since.get_or_insert(now);
    }

    /// The line to log once [`EVERY`] has passed since the window started (and a new window
    /// from `now`), or `None` before that.
    pub(crate) fn line(&mut self, now: Instant) -> Option<String> {
        let since = self.since?;
        let elapsed = now.saturating_duration_since(since);
        if elapsed < EVERY {
            return None;
        }
        let seconds = elapsed.as_secs_f64();
        let rate = |count: u64| count as f64 / seconds;
        let host = self.host.map_or("-".to_owned(), |(first, last, allowed)| {
            format!(
                "{:.2} of {allowed:.1}",
                (last - first).as_secs_f64() / seconds
            )
        });
        let line = format!(
            "pages (NUI) numbers: polls {:.1}/s, presents {:.1}/s, pictures {:.1}/s, upload \
             {} ms (average/longest), copies lost {}, callbacks {} (to the server {} ms, \
             answered {} ms), host processors used {host}",
            rate(self.polls),
            rate(self.presents),
            rate(self.uploads.count),
            self.uploads.milliseconds(),
            self.lost,
            self.answered.count,
            self.to_server.milliseconds(),
            self.answered.milliseconds(),
        );
        // The callbacks still on their way, and the host's count, go on into the next window.
        let callbacks = std::mem::take(&mut self.callbacks);
        let host = self.host.map(|(_, last, allowed)| (last, last, allowed));
        *self = Self {
            since: Some(now),
            host,
            callbacks,
            ..Self::default()
        };
        Some(line)
    }
}

/// The game's window, fed while the switch is on.
static WINDOW: Mutex<Option<Window>> = Mutex::new(None);

/// Feed the game's window, when the numbers are on.
fn count(feed: impl FnOnce(&mut Window, Instant)) {
    if !crate::platform::settings::pages_stats() {
        return;
    }
    let now = Instant::now();
    let mut window = WINDOW.lock().unwrap_or_else(|e| e.into_inner());
    feed(window.get_or_insert_with(Window::default), now);
}

pub(crate) fn polled() {
    count(|window, now| window.polled(now));
}

pub(crate) fn presented() {
    count(|window, now| window.presented(now));
}

pub(crate) fn uploaded(time: Duration, taken: bool) {
    count(|window, now| window.uploaded(now, time, taken));
}

pub(crate) fn heard(id: u64) {
    count(|window, now| window.heard(now, id));
}

pub(crate) fn pushed(id: u64) {
    count(|window, now| window.pushed(now, id));
}

pub(crate) fn answered(id: u64) {
    count(|window, now| window.answered(now, id));
}

/// The host's processor time and share, and the numbers logged when they are due.
pub(crate) fn host(time: Option<Duration>, allowed: f32) {
    count(|window, now| {
        if let Some(time) = time {
            window.host(now, time, allowed);
        }
        if let Some(line) = window.line(now) {
            tracing::info!("{line}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    #[test]
    fn a_measure_keeps_the_count_the_average_and_the_longest() {
        let mut measure = Measure::default();
        assert_eq!(measure.milliseconds(), "-");
        for time in [2, 4, 9] {
            measure.add(ms(time));
        }
        assert_eq!(measure.count, 3);
        assert_eq!(measure.milliseconds(), "5.0/9.0");
    }

    #[test]
    fn the_line_comes_every_five_seconds_with_the_rates_and_times() {
        let start = Instant::now();
        let mut window = Window::default();
        assert_eq!(window.line(start), None);
        for frame in 0..150 {
            let at = start + ms(frame * 33);
            window.polled(at);
            window.presented(at);
        }
        window.uploaded(start, ms(2), true);
        window.uploaded(start, ms(4), true);
        window.uploaded(start, ms(1), false);
        window.heard(start + ms(100), 7);
        window.pushed(start + ms(103), 7);
        window.answered(start + ms(140), 7);
        // Answered without being sent (taken in the game): counted as answered only.
        window.heard(start + ms(200), 8);
        window.answered(start + ms(210), 8);
        // Still on its way at the end of the window.
        window.heard(start + ms(4_900), 9);
        window.host(start, ms(1_000), 4.0);
        window.host(start + ms(4_000), ms(6_000), 4.0);
        assert_eq!(window.line(start + ms(4_999)), None);
        let line = window.line(start + EVERY).unwrap();
        assert_eq!(
            line,
            "pages (NUI) numbers: polls 30.0/s, presents 30.0/s, pictures 0.4/s, upload \
             3.0/4.0 ms (average/longest), copies lost 1, callbacks 2 (to the server 3.0/3.0 \
             ms, answered 25.0/40.0 ms), host processors used 1.00 of 4.0"
        );
        // A new window: nothing counted yet, the callback on its way kept.
        assert_eq!(window.line(start + EVERY + ms(10)), None);
        window.pushed(start + EVERY + ms(20), 9);
        window.host(start + EVERY + ms(20), ms(6_500), 4.0);
        let line = window.line(start + EVERY * 2).unwrap();
        assert!(line.contains("polls 0.0/s"), "{line}");
        assert!(line.contains("to the server 120.0/120.0 ms"), "{line}");
        assert!(line.contains("host processors used 0.10 of 4.0"), "{line}");
    }

    #[test]
    fn a_new_host_starts_its_count_again_and_old_callbacks_are_let_go() {
        let start = Instant::now();
        let mut window = Window::default();
        window.host(start, ms(9_000), 2.0);
        window.host(start + ms(10), ms(500), 2.0);
        assert_eq!(window.host, Some((ms(500), ms(500), 2.0)));
        for id in 0..=CALLBACKS_FOLLOWED as u64 {
            window.heard(start + ms(id), id);
        }
        assert_eq!(window.callbacks.len(), CALLBACKS_FOLLOWED);
        assert!(!window.callbacks.contains_key(&0));
    }
}
