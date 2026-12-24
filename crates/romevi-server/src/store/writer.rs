// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A file's writer: a thread of its own that does what it is given in the order it was given, so
//! nobody who answers a player waits for the disk. What was given and is not written yet is lost
//! only when the server is killed; a server that stops waits for it ([`Writer::finish`]).
//!
//! A write that fails is tried again until it works. One that takes long is said once, with the
//! disk as the reason, by a second thread: the first one is waiting for that disk.
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// How long a write may take before the console hears of it.
const LONG: Duration = Duration::from_secs(3);
/// How long the console hears no more of slow writes to the same file once it was told.
const SAY_AGAIN: Duration = Duration::from_secs(60);
/// How long a failed write waits before it is tried again.
const TRY_AGAIN: Duration = Duration::from_secs(1);

/// What a writer's thread does its jobs on.
pub(crate) trait Target: Send + 'static {
    type Job: Send + 'static;

    /// Writes `jobs`, the first one first, and takes out those that are on the disk. After an
    /// error those left are given again.
    fn write(&mut self, jobs: &mut VecDeque<Self::Job>) -> Result<(), String>;
}

/// What the writer's threads and those who give it jobs share.
struct Desk<J> {
    state: Mutex<State<J>>,
    changed: Condvar,
    /// The file, as the console names it.
    name: String,
}

struct State<J> {
    waiting: VecDeque<J>,
    /// The jobs ever given, and those on the disk.
    given: u64,
    written: u64,
    /// When the write under way began.
    began: Option<Instant>,
    /// When the console last heard that a write is slow.
    said: Option<Instant>,
    /// The write under way was said to be slow.
    slow: bool,
    /// The last try failed.
    failing: bool,
    /// No more jobs come: what waits is written, then the threads end.
    stopping: bool,
    ended: bool,
}

impl<J> Desk<J> {
    fn state(&self) -> MutexGuard<'_, State<J>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State<J>>) -> MutexGuard<'a, State<J>> {
        self.changed.wait(state).unwrap_or_else(|e| e.into_inner())
    }

    fn wait_for<'a>(
        &self,
        state: MutexGuard<'a, State<J>>,
        time: Duration,
    ) -> MutexGuard<'a, State<J>> {
        self.changed
            .wait_timeout(state, time)
            .unwrap_or_else(|e| e.into_inner())
            .0
    }
}

/// The handle to a file's writer. Dropping it writes what waits first.
pub(crate) struct Writer<J: Send + 'static> {
    desk: Arc<Desk<J>>,
    threads: Vec<JoinHandle<()>>,
}

impl<J: Send + 'static> std::fmt::Debug for Writer<J> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Writer({})", self.desk.name)
    }
}

impl<J: Send + 'static> Writer<J> {
    /// Starts the writer of `target`, which the console calls `name`.
    pub(crate) fn start(name: String, target: impl Target<Job = J>) -> std::io::Result<Self> {
        let desk = Arc::new(Desk {
            state: Mutex::new(State {
                waiting: VecDeque::new(),
                given: 0,
                written: 0,
                began: None,
                said: None,
                slow: false,
                failing: false,
                stopping: false,
                ended: false,
            }),
            changed: Condvar::new(),
            name,
        });
        // Dropped on a failure below, it ends the thread already started.
        let mut writer = Self {
            desk: Arc::clone(&desk),
            threads: Vec::new(),
        };
        let watched = Arc::clone(&desk);
        writer.threads.push(
            std::thread::Builder::new()
                .name("romevi-disk".into())
                .spawn(move || work(&desk, target))?,
        );
        writer.threads.push(
            std::thread::Builder::new()
                .name("romevi-disk-watch".into())
                .spawn(move || watch(&watched))?,
        );
        Ok(writer)
    }

    /// Gives the writer a job; never waits for the disk.
    pub(crate) fn give(&self, job: J) {
        let mut state = self.desk.state();
        if state.ended {
            debug!("server", "{}: a change after its last save", self.desk.name);
            return;
        }
        state.waiting.push_back(job);
        state.given += 1;
        drop(state);
        self.desk.changed.notify_all();
    }

    /// Waits until every job given so far is on the disk; false when the writer ended without
    /// writing them.
    #[cfg(test)]
    pub(crate) fn flush(&self) -> bool {
        let mut state = self.desk.state();
        let given = state.given;
        while state.written < given && !state.ended {
            state = self.desk.wait(state);
        }
        state.written >= given
    }

    /// The last save, when the server stops: writes what waits and ends. However long the disk
    /// takes is waited for; a write that fails now is not tried again, and what is lost is said.
    pub(crate) fn finish(&self) {
        let mut state = self.desk.state();
        state.stopping = true;
        self.desk.changed.notify_all();
        while !state.ended {
            state = self.desk.wait(state);
        }
    }
}

impl<J: Send + 'static> Drop for Writer<J> {
    fn drop(&mut self) {
        if self.threads.is_empty() {
            return;
        }
        self.finish();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// Says that the writer ended, however its thread did: nobody waits for one that panicked.
struct Ending<'a, J>(&'a Desk<J>);

impl<J> Drop for Ending<'_, J> {
    fn drop(&mut self) {
        let mut state = self.0.state();
        state.ended = true;
        state.began = None;
        drop(state);
        self.0.changed.notify_all();
    }
}

/// The writer's thread.
fn work<T: Target>(desk: &Desk<T::Job>, mut target: T) {
    let _ending = Ending(desk);
    let mut state = desk.state();
    loop {
        while state.waiting.is_empty() && !state.stopping {
            state = desk.wait(state);
        }
        if state.waiting.is_empty() {
            return;
        }
        let mut jobs = std::mem::take(&mut state.waiting);
        let taken = jobs.len();
        let began = Instant::now();
        state.began = Some(began);
        let last_try = state.stopping;
        drop(state);
        desk.changed.notify_all();

        let result = target.write(&mut jobs);

        state = desk.state();
        state.began = None;
        state.written += (taken - jobs.len()) as u64;
        // Those not written come first again.
        jobs.append(&mut state.waiting);
        state.waiting = jobs;
        if std::mem::take(&mut state.slow) {
            info!(
                "server",
                "{}: saved again; that took {} seconds",
                desk.name,
                began.elapsed().as_secs()
            );
        }
        match result {
            Ok(()) => {
                if std::mem::take(&mut state.failing) {
                    info!("server", "{}: saving works again", desk.name);
                }
            }
            Err(why) if last_try => {
                error!(
                    "server",
                    "{}: {} changes could not be saved and are lost: {why}",
                    desk.name,
                    state.waiting.len()
                );
                return;
            }
            Err(why) => {
                if !std::mem::replace(&mut state.failing, true) {
                    warn!(
                        "server",
                        "{} could not be saved and is tried again until it works: {why}", desk.name
                    );
                }
                desk.changed.notify_all();
                let until = Instant::now() + TRY_AGAIN;
                while !state.stopping {
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        break;
                    }
                    state = desk.wait_for(state, left);
                }
            }
        }
        desk.changed.notify_all();
    }
}

/// The watching thread: says a write that takes long while it still does.
fn watch<J>(desk: &Desk<J>) {
    let mut state = desk.state();
    while !state.ended {
        let Some(began) = state.began.filter(|_| !state.slow) else {
            state = desk.wait(state);
            continue;
        };
        let left = LONG.saturating_sub(began.elapsed());
        if !left.is_zero() {
            state = desk.wait_for(state, left);
            continue;
        }
        if state.said.is_some_and(|at| at.elapsed() < SAY_AGAIN) {
            // Said a moment ago: the next slow one after that is said again.
            state = desk.wait_for(state, SAY_AGAIN);
            continue;
        }
        state.said = Some(Instant::now());
        state.slow = true;
        warn!(
            "server",
            "the disk is slow: saving {} has taken {} seconds so far (another program may be busy on that disk). Players are not held up; what is not saved yet is lost only if the server is killed",
            desk.name,
            began.elapsed().as_secs()
        );
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::mpsc;

    /// How long a test waits for something that must come.
    const PATIENCE: Duration = Duration::from_secs(20);

    /// Keeps what it is given, one at a time, each only once the test lets it; `fails` tries
    /// fail first.
    struct Slow {
        let_go: mpsc::Receiver<()>,
        kept: Arc<Mutex<Vec<u32>>>,
        fails: usize,
    }

    impl Target for Slow {
        type Job = u32;

        fn write(&mut self, jobs: &mut VecDeque<u32>) -> Result<(), String> {
            while let Some(job) = jobs.front() {
                let _ = self.let_go.recv();
                if self.fails > 0 {
                    self.fails -= 1;
                    return Err("no room".to_owned());
                }
                self.kept.lock().unwrap().push(*job);
                jobs.pop_front();
            }
            Ok(())
        }
    }

    fn slow(fails: usize) -> (Writer<u32>, mpsc::Sender<()>, Arc<Mutex<Vec<u32>>>) {
        let (go, let_go) = mpsc::channel();
        let kept = Arc::<Mutex<Vec<u32>>>::default();
        let target = Slow {
            let_go,
            kept: Arc::clone(&kept),
            fails,
        };
        let writer = Writer::start("a test file".to_owned(), target).unwrap();
        (writer, go, kept)
    }

    #[test]
    fn giving_never_waits_and_the_order_holds() {
        let (writer, go, kept) = slow(0);
        let began = Instant::now();
        for job in 0..100 {
            writer.give(job);
        }
        assert!(began.elapsed() < PATIENCE);
        assert!(kept.lock().unwrap().is_empty());
        // The disk answers from now on.
        drop(go);
        assert!(writer.flush());
        assert_eq!(*kept.lock().unwrap(), (0..100).collect::<Vec<_>>());
    }

    #[test]
    fn a_failed_write_is_tried_again_in_its_place() {
        let (writer, go, kept) = slow(1);
        drop(go);
        for job in 0..3 {
            writer.give(job);
        }
        assert!(writer.flush());
        assert_eq!(*kept.lock().unwrap(), [0, 1, 2]);
    }

    #[test]
    fn stopping_waits_for_what_was_given() {
        let (writer, go, kept) = slow(0);
        writer.give(1);
        writer.give(2);
        let stopping = std::thread::spawn(move || {
            writer.finish();
            // Too late: said nowhere, and nobody waits for it.
            writer.give(3);
        });
        std::thread::sleep(Duration::from_millis(100));
        assert!(!stopping.is_finished());
        drop(go);
        stopping.join().unwrap();
        assert_eq!(*kept.lock().unwrap(), [1, 2]);
    }

    #[test]
    fn a_stop_does_not_wait_for_a_disk_that_refuses() {
        let (writer, go, kept) = slow(usize::MAX);
        drop(go);
        writer.give(1);
        writer.finish();
        assert!(kept.lock().unwrap().is_empty());
    }

    #[test]
    fn a_long_write_is_marked_as_slow_while_it_lasts() {
        let (writer, go, _) = slow(0);
        writer.give(1);
        let began = Instant::now();
        while !writer.desk.state().slow {
            assert!(began.elapsed() < PATIENCE, "never said");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(began.elapsed() >= LONG);
        go.send(()).unwrap();
        assert!(writer.flush());
        assert!(!writer.desk.state().slow);
    }
}
