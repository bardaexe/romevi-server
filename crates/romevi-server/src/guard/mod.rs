// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's side of the anti-cheat's interface (`romevi_guard_api`). The anti-cheat is a
//! program of its own that this repository does not hold. The server tells it what happens
//! (`feed`: the players' samples in `samples`, what their games are ordered in `orders`, what
//! resources' code may do there in `functions`, what goes on for a player in `holds`), runs it
//! in a process of its own (`host`), and keeps what comes back as flags (`flags`) by the owner's
//! settings (`settings`). Nothing here judges a player.
//!
//! Without it the server runs on its own rules alone and says so.
pub(crate) mod feed;
pub(crate) mod flagged;
pub(crate) mod flags;
pub(crate) mod functions;
pub(crate) mod holds;
pub(crate) mod host;
pub(crate) mod library;
pub(crate) mod orders;
pub(crate) mod rates;
pub(crate) mod samples;
pub(crate) mod settings;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

pub use library::run as run_host;
/// What the log says once at start without an anti-cheat.
pub(crate) use romevi_guard_api::stub::NOTICE;

/// Everything the server keeps for the anti-cheat. Each lock is taken alone, never under
/// another of these or the world's.
#[derive(Default)]
pub(crate) struct Guard {
    pub(crate) feed: feed::Feed,
    samples: Mutex<samples::Samples>,
    holds: Mutex<holds::Holds>,
    functions: Mutex<functions::Functions>,
    flags: Mutex<flags::Flags>,
    rates: Mutex<rates::Rates>,
    state: Mutex<host::State>,
    stopping: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Guard {
    pub(crate) fn samples(&self) -> MutexGuard<'_, samples::Samples> {
        lock(&self.samples)
    }

    pub(crate) fn holds(&self) -> MutexGuard<'_, holds::Holds> {
        lock(&self.holds)
    }

    pub(crate) fn functions(&self) -> MutexGuard<'_, functions::Functions> {
        lock(&self.functions)
    }

    pub(crate) fn flags(&self) -> MutexGuard<'_, flags::Flags> {
        lock(&self.flags)
    }

    pub(crate) fn rates(&self) -> MutexGuard<'_, rates::Rates> {
        lock(&self.rates)
    }

    pub(crate) fn state(&self) -> host::State {
        lock(&self.state).clone()
    }

    fn set_state(&self, state: host::State) {
        *lock(&self.state) = state;
    }

    /// Whether the anti-cheat runs and is told what happens.
    pub(crate) fn detecting(&self) -> bool {
        self.state() == host::State::Running
    }

    /// The server closes: the process ends and is not started again.
    pub(crate) fn stop(&self) {
        self.stopping.store(true, Ordering::Release);
        self.feed.close();
    }

    fn stopping(&self) -> bool {
        self.stopping.load(Ordering::Acquire)
    }

    /// How it stands, in the words of `status` and `anticheat`.
    pub(crate) fn describe(&self) -> String {
        match self.state() {
            host::State::Absent => "no detection: only the server's own rules apply".to_owned(),
            host::State::Starting => {
                "detection is starting: until then only the server's own rules apply".to_owned()
            }
            host::State::Running => "detection is running".to_owned(),
            host::State::Refused(why) => {
                format!("no detection ({why}): only the server's own rules apply")
            }
        }
    }
}
