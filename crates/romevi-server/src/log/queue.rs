// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The log's lines on their way out: a bounded queue and a thread of its own that writes them,
//! so a slow or stuck output (a console window with text marked, which holds every write, a
//! full pipe, a slow disk) never stalls the thread that logs, the world's tick among them. When
//! the queue is full a line is dropped and counted, and the writer says how many once it
//! catches up. Before the process exits, [`Queue::flush`] waits for what is queued, up to a
//! limit, so the last lines (an error on the way out) are written.
use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, SyncSender, TrySendError, sync_channel},
    },
    time::{Duration, Instant},
};

/// Where the writer thread puts each line.
pub(super) type Output = Box<dyn FnMut(String) + Send>;

/// Makes the line that tells how many lines were dropped, from their count.
pub(super) type Report = fn(u64) -> String;

/// What the writer thread and the loggers share: the dropped lines, and how far the writer got.
struct Progress {
    /// Lines dropped since the writer last said so.
    dropped: AtomicU64,
    /// Lines handed to the writer, and lines it has written (or dropped): `flush` waits until
    /// the second catches up with the first as it was.
    counts: Mutex<Counts>,
    written: Condvar,
}

#[derive(Default)]
struct Counts {
    queued: u64,
    done: u64,
}

/// The queue the loggers push to; its writer thread runs as long as the queue does.
pub(super) struct Queue {
    lines: SyncSender<String>,
    progress: Arc<Progress>,
}

impl Queue {
    /// A queue of up to `capacity` waiting lines, written by a new thread through `output`;
    /// `report` makes the line that tells of dropped ones. None when the thread can't start.
    pub(super) fn start(capacity: usize, output: Output, report: Report) -> Option<Queue> {
        let (lines, waiting) = sync_channel(capacity);
        let progress = Arc::new(Progress {
            dropped: AtomicU64::new(0),
            counts: Mutex::new(Counts::default()),
            written: Condvar::new(),
        });
        let shared = Arc::clone(&progress);
        std::thread::Builder::new()
            .name("log".into())
            .spawn(move || write_all(&waiting, output, report, &shared))
            .ok()?;
        Some(Queue { lines, progress })
    }

    /// Queues `line`; false when the queue was full (or its writer gone) and the line was
    /// dropped, which is counted. Never waits for the output.
    pub(super) fn push(&self, line: String) -> bool {
        if let Ok(mut counts) = self.progress.counts.lock() {
            counts.queued += 1;
        }
        match self.lines.try_send(line) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                self.progress.dropped.fetch_add(1, Ordering::Relaxed);
                self.progress.finished(1);
                false
            }
        }
    }

    /// Waits until every line queued so far is written, or `within` has passed (an output
    /// that is stuck); true when they were all written.
    pub(super) fn flush(&self, within: Duration) -> bool {
        let deadline = Instant::now() + within;
        let Ok(mut counts) = self.progress.counts.lock() else {
            return false;
        };
        let target = counts.queued;
        while counts.done < target {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            counts = match self.progress.written.wait_timeout(counts, left) {
                Ok((counts, _)) => counts,
                Err(_) => return false,
            };
        }
        true
    }
}

impl Progress {
    /// `lines` more lines are written or dropped.
    fn finished(&self, lines: u64) {
        if let Ok(mut counts) = self.counts.lock() {
            counts.done += lines;
        }
        self.written.notify_all();
    }

    /// The count of dropped lines since the last report, cleared.
    fn take_dropped(&self) -> u64 {
        self.dropped.swap(0, Ordering::Relaxed)
    }
}

/// The writer thread: each line out in turn, and after it a report of the lines dropped while
/// it waited, if any. Ends when the queue is dropped.
fn write_all(waiting: &Receiver<String>, mut output: Output, report: Report, progress: &Progress) {
    while let Ok(line) = waiting.recv() {
        output(line);
        let dropped = progress.take_dropped();
        if dropped > 0 {
            output(report(dropped));
        }
        progress.finished(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Sender, channel};

    /// Longer than these tests could take: a flush that waits this long has failed.
    const NEVER: Duration = Duration::from_secs(600);

    fn report(dropped: u64) -> String {
        format!("{dropped} dropped")
    }

    /// An output that keeps what it writes, tells `started` of each line it begins, and waits
    /// for one token from `gate` before it takes each line.
    fn held_output(
        written: Arc<Mutex<Vec<String>>>,
        started: Sender<String>,
        gate: Receiver<()>,
    ) -> Output {
        Box::new(move |line: String| {
            let _ = started.send(line.clone());
            let _ = gate.recv();
            written.lock().unwrap().push(line);
        })
    }

    #[test]
    fn lines_are_written_in_order_and_a_flush_waits_for_them() {
        let written = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&written);
        let output: Output = Box::new(move |line| kept.lock().unwrap().push(line));
        let queue = Queue::start(8, output, report).unwrap();
        for index in 0..5 {
            assert!(queue.push(format!("line {index}")));
        }
        assert!(queue.flush(NEVER));
        let expected: Vec<String> = (0..5).map(|index| format!("line {index}")).collect();
        assert_eq!(*written.lock().unwrap(), expected);
    }

    #[test]
    fn a_stuck_output_never_holds_the_logger_and_the_dropped_lines_are_counted() {
        const CAPACITY: usize = 3;
        let written = Arc::new(Mutex::new(Vec::new()));
        let (started, starts) = channel();
        let (open, gate) = channel();
        let output = held_output(Arc::clone(&written), started, gate);
        let queue = Queue::start(CAPACITY, output, report).unwrap();
        // The writer takes the first line and is stuck on it.
        assert!(queue.push("first".into()));
        assert_eq!(starts.recv().unwrap(), "first");
        // The queue fills, then the next lines are dropped without waiting.
        for index in 0..CAPACITY {
            assert!(queue.push(format!("waiting {index}")));
        }
        assert!(!queue.push("lost 1".into()));
        assert!(!queue.push("lost 2".into()));
        // The output comes back: everything queued is written, then the count of the rest.
        for _ in 0..(1 + CAPACITY + 1) {
            open.send(()).unwrap();
        }
        assert!(queue.flush(NEVER));
        let mut expected = vec!["first".to_owned(), report(2)];
        expected.extend((0..CAPACITY).map(|index| format!("waiting {index}")));
        assert_eq!(*written.lock().unwrap(), expected);
    }

    #[test]
    fn a_flush_gives_up_on_an_output_that_stays_stuck() {
        let written = Arc::new(Mutex::new(Vec::new()));
        let (started, starts) = channel();
        let (open, gate) = channel();
        let output = held_output(Arc::clone(&written), started, gate);
        let queue = Queue::start(2, output, report).unwrap();
        assert!(queue.push("stuck".into()));
        assert_eq!(starts.recv().unwrap(), "stuck");
        assert!(!queue.flush(Duration::ZERO));
        open.send(()).unwrap();
        assert!(queue.flush(NEVER));
        assert_eq!(*written.lock().unwrap(), vec!["stuck".to_owned()]);
    }

    #[test]
    fn a_flush_with_nothing_queued_returns_at_once() {
        let queue = Queue::start(1, Box::new(|_| {}), report).unwrap();
        assert!(queue.flush(Duration::ZERO));
    }
}
