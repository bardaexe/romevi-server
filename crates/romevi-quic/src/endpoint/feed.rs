// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A stream that a connection's lane writes by itself: the application gives it a [`Feed`] once
//! and wakes it when there is something, and no thread waits on the stream. The lane asks the
//! feed for what is next only when all before is written, so what a slow peer does not take
//! stays with the application, which bounds it.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use quinn_proto::{StreamId, VarInt, WriteError};

use crate::stream::Stream;

use super::drive::Worker;
use super::order::holds_nothing;
use super::state::{Shared, Slot};

/// The pieces a feed is asked for in one turn: one that always has more leaves room for the
/// lane's other connections.
const PIECES_A_TURN: usize = 8;

/// What is written on a stream, a piece at a time.
pub trait Feed: Send {
    /// Puts what is to be written next into `out`, which is empty; nothing when nothing is due.
    /// False when that is the last: the stream is finished after it. Called with every turn of
    /// the connection (at least as often as its keep-alives come), and after [`Feeder::wake`];
    /// never two threads at once, and with none of the endpoint's locks held.
    fn fill(&mut self, out: &mut Vec<u8>) -> bool;
}

/// Wakes the lane that writes a [`Feed`]. It keeps neither the connection nor the endpoint.
#[derive(Clone)]
pub struct Feeder {
    shared: Weak<Shared>,
    slot: Weak<Slot>,
}

impl Feeder {
    /// The feed has something: its lane asks it soon. Nothing once the connection is gone.
    pub fn wake(&self) {
        if let (Some(shared), Some(slot)) = (self.shared.upgrade(), self.slot.upgrade()) {
            shared.want(&slot);
        }
    }
}

/// A stream being fed.
pub(super) struct Fed {
    stream: StreamId,
    feed: Box<dyn Feed>,
    /// The piece being written, and how much of it is.
    out: Vec<u8>,
    written: usize,
    /// The piece is the last.
    ending: bool,
    /// How long the peer may take nothing before the stream is given up, and since when it does.
    patience: Duration,
    stuck_since: Option<Instant>,
}

impl Stream {
    /// Hands the sending side to the connection's lane, which writes what `feed` gives it until
    /// that ends, the connection does, or the peer took nothing for `patience`. Then the feed
    /// is dropped. It takes the place of the connection's feed before. Only for a connection
    /// that came in at an endpoint that serves ([`crate::Endpoint::serve_datagrams`]).
    pub fn feed(self, feed: Box<dyn Feed>, patience: Duration) -> Feeder {
        let (connection, stream) = self.into_parts();
        let (shared, slot) = (connection.endpoint().shared(), connection.slot());
        let fed = Fed {
            stream,
            feed,
            out: Vec::new(),
            written: 0,
            ending: false,
            patience,
            stuck_since: None,
        };
        let before = slot.feed.lock().replace(fed);
        if let Some(before) = before {
            before.end(slot);
        }
        shared.want(slot);
        Feeder {
            shared: Arc::downgrade(shared),
            slot: Arc::downgrade(slot),
        }
    }
}

/// What came of writing a piece.
enum Wrote {
    All,
    Some,
    /// The stream or its connection ended.
    Ended,
}

impl Fed {
    /// Writes what is due, as far as the peer's window goes; false when the stream is over.
    /// `more` is set when it stopped with something left that would have gone.
    fn run(&mut self, slot: &Slot, more: &mut bool) -> bool {
        for _ in 0..PIECES_A_TURN {
            if self.written == self.out.len() {
                if self.ending {
                    return false;
                }
                self.out.clear();
                self.written = 0;
                let (feed, out) = (&mut self.feed, &mut self.out);
                // One that panicked said so already; its stream ends and its lane goes on.
                let goes_on = catch_unwind(AssertUnwindSafe(|| feed.fill(out)));
                self.ending = !goes_on.unwrap_or(false);
                if self.out.is_empty() {
                    return !self.ending;
                }
            }
            match self.write(slot) {
                Wrote::All => {}
                Wrote::Some => return self.waits(Instant::now()),
                Wrote::Ended => return false,
            }
        }
        *more = true;
        true
    }

    fn write(&mut self, slot: &Slot) -> Wrote {
        let mut guard = slot.entry.lock();
        let Some(entry) = guard.as_mut() else {
            return Wrote::Ended;
        };
        while self.written < self.out.len() {
            let mut stream = entry.conn.send_stream(self.stream);
            match stream.write(&self.out[self.written..]) {
                Ok(written) => {
                    self.written += written;
                    self.stuck_since = None;
                }
                Err(WriteError::Blocked) => return Wrote::Some,
                Err(WriteError::Stopped(_) | WriteError::ClosedStream) => return Wrote::Ended,
            }
        }
        Wrote::All
    }

    /// Whether a peer that takes nothing at `now` is waited for longer.
    fn waits(&mut self, now: Instant) -> bool {
        let since = *self.stuck_since.get_or_insert(now);
        now.saturating_duration_since(since) < self.patience
    }

    /// Finishes the stream; the feed is dropped with none of the endpoint's locks held.
    fn end(self, slot: &Slot) {
        if let Some(entry) = slot.entry.lock().as_mut() {
            let _ = entry.conn.send_stream(self.stream).finish();
            let _ = entry
                .conn
                .recv_stream(self.stream)
                .stop(VarInt::from_u32(0));
        }
        holds_nothing();
    }
}

impl Slot {
    /// The connection is gone: so is its feed. Called with none of the endpoint's locks held.
    pub(super) fn drop_feed(&self) {
        let fed = self.feed.lock().take();
        holds_nothing();
        drop(fed);
    }
}

impl Worker<'_> {
    /// Writes what `slot`'s feed has due. During the connection's turn, before it is served, so
    /// that what is written goes with everything else.
    pub(super) fn feed(&self, slot: &Arc<Slot>) {
        let Some(mut fed) = slot.feed.lock().take() else {
            return;
        };
        holds_nothing();
        let mut more = false;
        let goes_on = fed.run(slot, &mut more);
        if goes_on {
            let mut kept = slot.feed.lock();
            // One that took its place meanwhile stays.
            if kept.is_none() {
                *kept = Some(fed);
                drop(kept);
                if more {
                    self.shared.want(slot);
                }
                return;
            }
        }
        fed.end(slot);
    }
}
