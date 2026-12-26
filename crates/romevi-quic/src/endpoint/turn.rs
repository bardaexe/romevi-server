// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whose turn it is on a connection: a connection waits in at most one lane's queue and is
//! worked on by at most one lane, and work that comes meanwhile is neither lost nor done beside
//! it. That is all that keeps a connection's packets in order when many threads serve many
//! connections, wherever each connection is queued next.
//!
//! Who has something for a connection puts it there first and calls [`Turn::wanted`] after. The
//! lane calls [`Turn::begin`] before it looks and [`Turn::finish`] when it is done. Each is one
//! step on one atomic, so the tests can try every order of them.

use std::sync::atomic::{AtomicU8, Ordering};

/// Nobody has anything for it.
const IDLE: u8 = 0;
/// It waits in a lane's queue.
const QUEUED: u8 = 1;
/// A lane works on it.
const RUNNING: u8 = 2;
/// A lane works on it, and something came that the lane may not have seen.
const WANTED_AGAIN: u8 = 3;

/// A connection's turn.
#[derive(Debug, Default)]
pub(super) struct Turn(AtomicU8);

impl Turn {
    /// There is something for the connection. True when the caller must put it in a lane's queue
    /// now: exactly one of all who want it is told so.
    #[must_use]
    pub(super) fn wanted(&self) -> bool {
        let next = |state| match state {
            IDLE => Some(QUEUED),
            RUNNING => Some(WANTED_AGAIN),
            _ => None,
        };
        self.0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, next)
            == Ok(IDLE)
    }

    /// A lane took the connection from its queue, or looks at it once more in the same turn:
    /// whatever was put there until now is seen by what the lane does next.
    pub(super) fn begin(&self) {
        self.0.swap(RUNNING, Ordering::AcqRel);
    }

    /// The lane is done with the connection. True when the lane must queue it again (at the
    /// back): it left something (`more`), or something came meanwhile.
    #[must_use]
    pub(super) fn finish(&self, more: bool) -> bool {
        if !more
            && self
                .0
                .compare_exchange(RUNNING, IDLE, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            return false;
        }
        self.0.store(QUEUED, Ordering::Release);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two who have work, two pieces each, and two lanes, all somewhere in what they do. Every
    /// step below is one the real threads take at once: an atomic, or a mutex held.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
    struct Moment {
        turn: u8,
        /// How often the connection stands in a queue.
        queued: u8,
        /// Pieces put there, and pieces a lane saw.
        put: u8,
        seen: u8,
        /// How many steps each worker took: put, say, put, say.
        workers: [u8; 2],
        /// Where each lane is: at the queue, begun, or done looking.
        lanes: [u8; 2],
    }

    const PIECES: u8 = 2;

    impl Moment {
        /// `step` of the real [`Turn`] in this moment.
        fn turned<T>(&mut self, step: impl FnOnce(&Turn) -> T) -> T {
            let turn = Turn(AtomicU8::new(self.turn));
            let said = step(&turn);
            self.turn = turn.0.into_inner();
            said
        }

        /// The moments that can come next: one thread takes its next step.
        fn next(self) -> Vec<Self> {
            let mut next = Vec::new();
            for worker in 0..self.workers.len() {
                let mut now = self;
                let step = now.workers[worker];
                if step == 2 * PIECES {
                    continue;
                }
                now.workers[worker] += 1;
                if step.is_multiple_of(2) {
                    now.put += 1;
                } else {
                    now.queued += u8::from(now.turned(Turn::wanted));
                }
                next.push(now);
            }
            for lane in 0..self.lanes.len() {
                let mut now = self;
                match now.lanes[lane] {
                    0 if now.queued == 0 => continue,
                    0 => {
                        now.queued -= 1;
                        now.turned(Turn::begin);
                    }
                    1 => now.seen = now.put,
                    _ => now.queued += u8::from(now.turned(|turn| turn.finish(false))),
                }
                now.lanes[lane] = (now.lanes[lane] + 1) % 3;
                next.push(now);
            }
            next
        }
    }

    #[test]
    fn no_order_of_steps_loses_work_or_puts_two_lanes_on_a_connection() {
        let mut known = std::collections::BTreeSet::new();
        let mut open = vec![Moment::default()];
        let mut ends = 0;
        while let Some(moment) = open.pop() {
            if !known.insert(moment) {
                continue;
            }
            assert!(moment.queued <= 1, "queued twice: {moment:?}");
            let working = moment.lanes.iter().filter(|lane| **lane > 0).count();
            assert!(working <= 1, "two lanes on one connection: {moment:?}");
            let next = moment.next();
            if next.is_empty() {
                // Nobody has anything left to do: all that was put there was seen.
                assert_eq!((moment.put, moment.seen), (2 * PIECES, 2 * PIECES));
                assert_eq!(moment.turn, IDLE);
                ends += 1;
            }
            open.extend(next);
        }
        assert!(ends > 0 && known.len() > 100, "{} moments", known.len());
    }

    #[test]
    fn what_a_lane_left_is_queued_again_once() {
        let turn = Turn::default();
        assert!(turn.wanted());
        assert!(!turn.wanted(), "it is queued already");
        turn.begin();
        assert!(turn.finish(true), "the lane left something");
        turn.begin();
        assert!(!turn.wanted(), "the lane queues it");
        assert!(turn.finish(false));
        turn.begin();
        assert!(!turn.finish(false));
        assert!(turn.wanted(), "idle again");
    }
}
