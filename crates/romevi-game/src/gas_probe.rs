// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Development probe for the game's gas stations: with the word `gas-stations` in
//! `ROMEVI_WORLD_PROBE` ([`crate::probe`]), the game's shop service may start and run in free
//! roam for gas stations, and for nothing else ([`crate::shop_type`]). Never on for players.
//!
//! One program runs every kind of shop, so free roam keeps the threads started here by their
//! number, never the program: a shop's thread from before free roam still ends.
//!
//! While the stations' Repair row is not to be offered and this build's call could not be
//! replaced to leave it out (`crate::repair_service::stations_kept_closed`), no station starts
//! and the ones that run are not kept: the menu that would offer the row does not run.
//!
//! What the probe learns is written by the client (`frame/gas_probe.rs`).

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::image::Image;
use crate::shop_type::{self, Found, GAS_STATION, SHOP_SERVICE};

/// Arguments looked through at most in each [`LOOKS_EVERY`]; the starts past that are refused.
const MOST_LOOKS: usize = 8;
const LOOKS_EVERY: Duration = Duration::from_secs(1);
/// The starts kept for the log between two frames.
const MOST_TOLD: usize = 32;

/// One start of the service that was looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Looked {
    pub found: Found,
    /// The thread the game started; 0 when it was refused or the game started none.
    pub thread: u32,
}

#[derive(Default)]
struct State {
    /// When the looks of this stretch began, and how many there were.
    since: Option<Instant>,
    looks: usize,
    /// What the last look found, until the game's answer to that start is known.
    last: Option<Found>,
    threads: Vec<u32>,
    told: Vec<Looked>,
}

impl State {
    const fn new() -> Self {
        Self {
            since: None,
            looks: 0,
            last: None,
            threads: Vec::new(),
            told: Vec::new(),
        }
    }

    /// Whether another argument may be looked through at `now`.
    fn may_look(&mut self, now: Instant) -> bool {
        let fresh = self
            .since
            .is_none_or(|since| now.saturating_duration_since(since) >= LOOKS_EVERY);
        if fresh {
            self.since = Some(now);
            self.looks = 0;
        }
        self.looks += 1;
        self.looks <= MOST_LOOKS
    }

    /// Take what a look found: whether the start goes through.
    fn found(&mut self, found: Found) -> bool {
        self.last = Some(found);
        found.kind() == Some(GAS_STATION)
    }

    /// The game's answer to the start just looked at.
    fn started(&mut self, thread: u32) {
        let Some(found) = self.last.take() else {
            return;
        };
        if thread != 0 && !self.threads.contains(&thread) {
            self.threads.push(thread);
        }
        if self.told.len() < MOST_TOLD {
            self.told.push(Looked { found, thread });
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State::new());

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// From the start hook: whether the probe lets the script `hash` start with the boxed argument at
/// `argument`.
pub fn may_start(hash: u32, argument: u64) -> bool {
    if !stations_open() || hash != SHOP_SERVICE || argument == 0 {
        return false;
    }
    let Some(image) = Image::get() else {
        return false;
    };
    let mut state = state();
    if !state.may_look(Instant::now()) {
        return false;
    }
    let own = image.base..image.base + image.size;
    let found = shop_type::of(argument, &own, |address| image.read(address));
    state.found(found)
}

/// From the start hook: what the game started; `thread` is 0 when nothing was.
pub(crate) fn started(hash: u32, thread: u32) {
    if hash == SHOP_SERVICE && crate::probe::gas_stations() {
        state().started(thread);
    }
}

/// Whether a gas station may run in this game: the probe is on and the Repair row is not one
/// that would be offered against the server's word.
fn stations_open() -> bool {
    crate::probe::gas_stations() && !crate::repair_service::stations_kept_closed()
}

/// Whether free roam leaves the script thread `thread` alone.
pub fn keeps(thread: u32) -> bool {
    stations_open() && state().threads.contains(&thread)
}

/// Whether a gas station's thread runs in this game, as last pruned by [`running`].
pub fn station_runs() -> bool {
    stations_open() && !state().threads.is_empty()
}

/// The starts looked at since the last call, for the log.
pub fn looked() -> Vec<Looked> {
    std::mem::take(&mut state().told)
}

/// The threads that run for a gas station, of those `alive` says still do; the others are
/// forgotten, so their numbers are never kept for another script.
pub fn running(alive: impl Fn(u32) -> bool) -> Vec<u32> {
    let mut state = state();
    state.threads.retain(|thread| alive(*thread));
    state.threads.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAS: Found = Found::Kind {
        kind: GAS_STATION,
        depth: 3,
    };
    const BANK: Found = Found::Kind {
        kind: 0x3A15_DB98,
        depth: 3,
    };

    #[test]
    fn only_a_gas_station_goes_through_and_its_thread_is_kept() {
        let mut state = State::new();
        assert!(!state.found(BANK));
        state.started(0);
        assert!(!state.found(Found::Several { depth: 2 }));
        state.started(0);
        assert!(!state.found(Found::Nothing { objects: 9 }));
        state.started(0);
        assert!(state.threads.is_empty());
        assert!(state.found(GAS));
        state.started(41);
        assert_eq!(state.threads, [41]);
        let told: Vec<u32> = state.told.iter().map(|looked| looked.thread).collect();
        assert_eq!(told, [0, 0, 0, 41]);
        // An answer with no look before it is another script's.
        state.started(42);
        assert_eq!(state.threads, [41]);
    }

    #[test]
    fn the_looks_are_bounded_in_each_second() {
        let start = Instant::now();
        let mut state = State::new();
        for _ in 0..MOST_LOOKS {
            assert!(state.may_look(start));
        }
        assert!(!state.may_look(start + LOOKS_EVERY / 2));
        assert!(state.may_look(start + LOOKS_EVERY));
    }

    #[test]
    fn nothing_starts_or_stays_while_the_probe_is_off() {
        assert!(!may_start(SHOP_SERVICE, 0x2_0000_0000));
        assert!(!keeps(41));
        assert!(!station_runs());
    }
}
