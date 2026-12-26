// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The recordings' upload: one thread that sends their parts on the capture stream
//! (`romevi_session::record`), opened on first use and kept for the session. Its
//! queue is bounded ([`QUEUE_MAX`]): a recording whose parts would pass it ends (`slow`), and one
//! whose part cannot be sent ends (`failed`).

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use romevi_link::CaptureLink;
use romevi_session::record::{End, PART_MAX};

/// The most bytes waiting to be sent, every recording together.
pub(crate) const QUEUE_MAX: usize = 4 * 1024 * 1024;
/// How long the thread waits for a part before it looks whether it should end.
const IDLE: Duration = Duration::from_millis(500);

#[derive(Default)]
struct Queue {
    parts: VecDeque<(u64, Vec<u8>)>,
    bytes: usize,
    /// Recordings whose upload went wrong, and how.
    broken: BTreeMap<u64, End>,
    /// A link to open the stream with, handed in by the session.
    link: Option<CaptureLink>,
    /// The session ended: the thread ends.
    closed: bool,
}

/// The upload, shared by the recordings and its thread.
#[derive(Default)]
pub(crate) struct Upload {
    queue: Mutex<Queue>,
    ready: Condvar,
}

impl Upload {
    fn lock(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queue `bytes` as the next part of recording `id`: false when they do not fit (the
    /// recording ends, `slow`) or are more than a part.
    pub(crate) fn push(&self, id: u64, bytes: Vec<u8>) -> bool {
        if bytes.is_empty() {
            return true;
        }
        let mut queue = self.lock();
        if queue.closed {
            return false;
        }
        if bytes.len() > PART_MAX || queue.bytes + bytes.len() > QUEUE_MAX {
            queue.broken.insert(id, End::Slow);
            return false;
        }
        queue.bytes += bytes.len();
        queue.parts.push_back((id, bytes));
        drop(queue);
        self.ready.notify_one();
        true
    }

    /// How recording `id`'s upload went wrong, if it did.
    pub(crate) fn broken(&self, id: u64) -> Option<End> {
        self.lock().broken.get(&id).copied()
    }

    /// Recording `id` ended: what is known of its upload goes.
    pub(crate) fn forget(&self, id: u64) {
        self.lock().broken.remove(&id);
    }

    /// Whether the thread needs a link to open its stream.
    pub(crate) fn wants_link(&self) -> bool {
        let queue = self.lock();
        queue.link.is_none() && !queue.parts.is_empty()
    }

    /// The link to open the stream with, from the session's connection.
    pub(crate) fn give_link(&self, link: CaptureLink) {
        self.lock().link = Some(link);
        self.ready.notify_one();
    }

    /// The session ended: nothing more is sent.
    pub(crate) fn close(&self) {
        let mut queue = self.lock();
        queue.closed = true;
        queue.parts.clear();
        queue.bytes = 0;
        drop(queue);
        self.ready.notify_all();
    }

    /// The next part, once there is one and a link to send it with; none once closed.
    fn next(&self) -> Option<(u64, Vec<u8>, CaptureLink)> {
        let mut queue = self.lock();
        loop {
            if queue.closed {
                return None;
            }
            if let Some(link) = queue.link.clone()
                && let Some((id, bytes)) = queue.parts.pop_front()
            {
                queue.bytes -= bytes.len();
                return Some((id, bytes, link));
            }
            queue = self
                .ready
                .wait_timeout(queue, IDLE)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Every byte of recording `id` that waits.
    #[cfg(all(test, windows))]
    pub(super) fn queued(&self, id: u64) -> Vec<u8> {
        let queue = self.lock();
        let parts = queue.parts.iter().filter(|(of, _)| *of == id);
        parts.flat_map(|(_, bytes)| bytes.iter().copied()).collect()
    }

    /// The link went with its connection (the stream failed): a new one is asked for.
    fn lose_link(&self) {
        self.lock().link = None;
    }

    fn broke(&self, id: u64, end: End) {
        self.lock().broken.insert(id, end);
    }
}

/// Sends the parts `upload` gets until it is closed, on a thread of its own.
pub(crate) fn start(upload: Arc<Upload>) {
    let started = std::thread::Builder::new()
        .name("romevi-capture-upload".into())
        .spawn(move || run(&upload));
    if let Err(error) = started {
        tracing::warn!("capture: the recordings' upload could not start: {error}");
    }
}

fn run(upload: &Upload) {
    let mut stream = None;
    while let Some((id, bytes, link)) = upload.next() {
        if stream.is_none() {
            match link.open() {
                Ok(opened) => stream = Some(opened),
                Err(error) => {
                    tracing::warn!("capture: the capture stream did not open: {error}");
                    upload.broke(id, End::Failed);
                    upload.lose_link();
                    continue;
                }
            }
        }
        let Some(open) = stream.as_mut() else {
            continue;
        };
        if let Err(error) = open.part(id, &bytes) {
            tracing::warn!("capture: a part of recording {id} was not sent: {error}");
            upload.broke(id, End::Failed);
            upload.lose_link();
            stream = None;
        }
    }
}
