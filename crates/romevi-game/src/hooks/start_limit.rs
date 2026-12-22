// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How often one script program may be started, and the programs that keep asking.
//!
//! The game ends itself when a script thread's own call stack is full: `+0x3DE5877` and
//! `+0x3DE5D73` are both `add rcx,0x38; cmp rcx,[rbp+0x58]; jb; int3` (frames of `0x38` bytes).
//! That happens when a script restarts another that is already running, over and over. The
//! start hook (`starts.rs`) refuses every program but the story's, Photo Mode and those the
//! development probe names; those let through had no limit, and one refused every frame was
//! silent after its first line.
//!
//! [`StartLimit`] lets a program start at most [`STARTS_PER_WINDOW`] times within
//! [`START_WINDOW`]; past that its starts are refused until it has not asked for a whole
//! window. [`Refusals`] counts each program's refused starts and tells, once, of one refused
//! [`RESTART_LOOP_REFUSALS`] times within [`RESTART_LOOP_WINDOW`]. Both are fixed tables of
//! [`MAX_TRACKED_PROGRAMS`] (the oldest replaced when full): the hook allocates nothing. What
//! they have to tell waits in the table until the frame takes it ([`Told`]).

use std::time::{Duration, Instant};

/// Starts of one program allowed within [`START_WINDOW`].
pub const STARTS_PER_WINDOW: u32 = 3;
pub const START_WINDOW: Duration = Duration::from_secs(1);
/// Refused starts of one program within [`RESTART_LOOP_WINDOW`] that make a restart loop.
pub const RESTART_LOOP_REFUSALS: u32 = 120;
pub const RESTART_LOOP_WINDOW: Duration = Duration::from_secs(10);
/// Programs each table follows at once.
pub const MAX_TRACKED_PROGRAMS: usize = 64;

/// Something to tell in the log, about one program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    /// It asked to start this many times within a window and is refused until it stops.
    Burst { program: u32, asked: u32 },
    /// It keeps asking to start while refused: a restart loop.
    Loop { program: u32 },
}

impl std::fmt::Display for Told {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Told::Burst { program, asked } => write!(
                out,
                "free roam: script {program:08X} asked to start {asked} times in a second; refused until it stops"
            ),
            Told::Loop { program } => write!(
                out,
                "free roam: script {program:08X} keeps asking to start (restart loop)"
            ),
        }
    }
}

/// One program in a table: since when it is counted, how many, when it was last seen, and
/// what it has to tell.
#[derive(Clone, Copy)]
struct Entry {
    program: u32,
    since: Instant,
    count: u32,
    seen: Instant,
    /// For the start limit: refusing now. For the refusals: the loop was told.
    marked: bool,
    told: Option<Told>,
}

/// A fixed table of programs, the oldest seen replaced when it is full.
struct Table([Option<Entry>; MAX_TRACKED_PROGRAMS]);

impl Table {
    const fn new() -> Self {
        Self([None; MAX_TRACKED_PROGRAMS])
    }

    /// The entry of `program`, made (counting from `now`) if it has none.
    fn entry(&mut self, program: u32, now: Instant) -> &mut Entry {
        let at = self
            .0
            .iter()
            .position(|entry| entry.is_some_and(|entry| entry.program == program))
            .or_else(|| self.0.iter().position(Option::is_none))
            .unwrap_or_else(|| self.oldest());
        let fresh = Entry {
            program,
            since: now,
            count: 0,
            seen: now,
            marked: false,
            told: None,
        };
        let entry = self.0[at].get_or_insert(fresh);
        if entry.program != program {
            *entry = fresh;
        }
        entry
    }

    fn oldest(&self) -> usize {
        (0..MAX_TRACKED_PROGRAMS)
            .min_by_key(|&at| self.0[at].map(|entry| entry.seen))
            .unwrap_or(0)
    }

    /// What the entries have to tell, taken.
    fn take(&mut self) -> impl Iterator<Item = Told> + '_ {
        self.0
            .iter_mut()
            .filter_map(|entry| entry.as_mut().and_then(|entry| entry.told.take()))
    }
}

/// How often each program may start.
pub struct StartLimit(Table);

impl StartLimit {
    pub const fn new() -> Self {
        Self(Table::new())
    }

    /// Whether `program` may start at `now`. Its first refusal in a burst is kept to tell.
    pub fn allow(&mut self, program: u32, now: Instant) -> bool {
        let entry = self.0.entry(program, now);
        let quiet = now.saturating_duration_since(entry.seen) >= START_WINDOW;
        let window_over = now.saturating_duration_since(entry.since) >= START_WINDOW;
        entry.seen = now;
        if (entry.marked && quiet) || (!entry.marked && window_over) {
            entry.since = now;
            entry.count = 0;
            entry.marked = false;
        }
        entry.count += 1;
        if entry.marked {
            return false;
        }
        if entry.count <= STARTS_PER_WINDOW {
            return true;
        }
        entry.marked = true;
        entry.told = Some(Told::Burst {
            program,
            asked: entry.count,
        });
        false
    }

    /// What it has to tell, taken.
    pub fn told(&mut self) -> impl Iterator<Item = Told> + '_ {
        self.0.take()
    }
}

impl Default for StartLimit {
    fn default() -> Self {
        Self::new()
    }
}

/// The refused starts of each program.
pub struct Refusals(Table);

impl Refusals {
    pub const fn new() -> Self {
        Self(Table::new())
    }

    /// A refused start of `program` at `now`; a restart loop is kept to tell, once a program.
    pub fn note(&mut self, program: u32, now: Instant) {
        let entry = self.0.entry(program, now);
        entry.seen = now;
        if now.saturating_duration_since(entry.since) >= RESTART_LOOP_WINDOW {
            entry.since = now;
            entry.count = 0;
        }
        entry.count += 1;
        if entry.count >= RESTART_LOOP_REFUSALS && !entry.marked {
            entry.marked = true;
            entry.told = Some(Told::Loop { program });
        }
    }

    /// What it has to tell, taken.
    pub fn told(&mut self) -> impl Iterator<Item = Told> + '_ {
        self.0.take()
    }
}

impl Default for Refusals {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHOTO_MODE: u32 = 0xE1B6_886F;

    fn at(start: Instant, milliseconds: u64) -> Instant {
        start + Duration::from_millis(milliseconds)
    }

    #[test]
    fn a_burst_is_refused_until_it_stops_and_told_once() {
        let start = Instant::now();
        let mut limit = StartLimit::new();
        for frame in 0..u64::from(STARTS_PER_WINDOW) {
            assert!(limit.allow(PHOTO_MODE, at(start, frame * 10)));
        }
        assert!(!limit.allow(PHOTO_MODE, at(start, 40)));
        let told: Vec<Told> = limit.told().collect();
        assert_eq!(
            told,
            [Told::Burst {
                program: PHOTO_MODE,
                asked: 4
            }]
        );
        assert_eq!(
            told[0].to_string(),
            "free roam: script E1B6886F asked to start 4 times in a second; refused until it stops"
        );
        // Asked on every frame: refused past the first window, as long as it asks.
        for frame in 5..200 {
            assert!(!limit.allow(PHOTO_MODE, at(start, frame * 16)));
        }
        assert_eq!(limit.told().count(), 0, "told once a burst");
        // Quiet for a whole window: it may start again.
        assert!(limit.allow(PHOTO_MODE, at(start, 200 * 16 + 1000)));
    }

    #[test]
    fn starts_spread_over_windows_are_all_allowed() {
        let start = Instant::now();
        let mut limit = StartLimit::new();
        for second in 0..10 {
            for step in 0..u64::from(STARTS_PER_WINDOW) {
                assert!(limit.allow(PHOTO_MODE, at(start, second * 1000 + step * 100)));
            }
        }
        assert_eq!(limit.told().count(), 0);
    }

    #[test]
    fn a_full_table_replaces_its_oldest_program() {
        let start = Instant::now();
        let mut limit = StartLimit::new();
        for program in 0..MAX_TRACKED_PROGRAMS as u32 {
            for step in 0..u64::from(STARTS_PER_WINDOW) {
                assert!(limit.allow(program, at(start, u64::from(program) + step)));
            }
        }
        // Program 0 is the oldest: a new program takes its place, and 0 counts afresh.
        assert!(limit.allow(1000, at(start, 500)));
        assert!(
            limit.allow(0, at(start, 501)),
            "0 was forgotten, so counts from one"
        );
        assert!(!limit.allow(63, at(start, 502)), "63 is still counted");
    }

    #[test]
    fn a_restart_loop_is_told_once() {
        let start = Instant::now();
        let mut refusals = Refusals::new();
        for frame in 0..u64::from(RESTART_LOOP_REFUSALS) - 1 {
            refusals.note(0x72E7_3A29, at(start, frame * 16));
        }
        assert_eq!(refusals.told().count(), 0);
        refusals.note(0x72E7_3A29, at(start, 2000));
        let told: Vec<Told> = refusals.told().collect();
        assert_eq!(
            told,
            [Told::Loop {
                program: 0x72E7_3A29
            }]
        );
        for frame in 0..500 {
            refusals.note(0x72E7_3A29, at(start, 3000 + frame * 16));
        }
        assert_eq!(refusals.told().count(), 0, "told once");
    }

    #[test]
    fn refusals_spread_past_the_window_are_no_loop() {
        let start = Instant::now();
        let mut refusals = Refusals::new();
        for second in 0..100 {
            refusals.note(0x9866_AF61, at(start, second * 1000));
        }
        assert_eq!(refusals.told().count(), 0);
    }
}
