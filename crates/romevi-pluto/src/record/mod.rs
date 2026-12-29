// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Recording which functions of a state run: how often each is called, from where, and how long
//! it runs itself. A [`Recorder`] belongs to one state and costs one look at a flag for each run
//! of a thread while it is off.
//!
//! What is kept is a tree of calls, not a list of them: it stops growing once every way through
//! the scripts was seen, so a long recording is no larger than a short one, and [`Limits`] holds
//! it in any case.

mod hook;
mod tree;

use tree::Tree;
pub use tree::{Function, Limits, Node, Recorded};

use mlua::{Lua, Thread};
use std::sync::{
    Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};

/// The recording of one state, on or off.
#[derive(Default)]
pub struct Recorder {
    on: AtomicBool,
    /// The recording, while none of the state's threads runs; the running thread has it then.
    kept: Mutex<Option<Box<Tree>>>,
}

impl Recorder {
    /// Records from the next run of a thread on; what was recorded before is dropped.
    pub fn start(&self, limits: Limits) {
        self.keep(Some(Box::new(Tree::new(limits))));
        self.on.store(true, Ordering::Relaxed);
    }

    /// Ends the recording: what it saw, or nothing when there was none. Call it between runs: a
    /// recording that is running is lost.
    pub fn stop(&self) -> Option<Recorded> {
        if !self.on.swap(false, Ordering::Relaxed) {
            return None;
        }
        self.take().map(|tree| tree.finished())
    }

    /// Whether it records.
    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    /// `run`, which resumes `thread` of `lua`: recorded while the recorder is on.
    pub fn run<T>(&self, lua: &Lua, thread: &Thread, run: impl FnOnce() -> T) -> T {
        if !self.is_on() {
            return run();
        }
        hook::recorded(self, lua, thread, run)
    }

    fn take(&self) -> Option<Box<Tree>> {
        self.kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    fn keep(&self, tree: Option<Box<Tree>>) {
        *self.kept.lock().unwrap_or_else(PoisonError::into_inner) = tree;
    }
}

#[cfg(test)]
mod tests;
