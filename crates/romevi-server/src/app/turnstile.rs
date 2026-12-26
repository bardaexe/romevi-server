// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The order of the syncs' decisions. Several threads answer syncs, one after the other under
//! the world's lock, and carry out what was decided once the lock is let go; so that what was
//! decided first reaches a game's push stream first, each takes a ticket while it holds the
//! lock and is served in the tickets' order.
//!
//! What other threads decide about street events is in that order too (`Hub::in_turn`): a game
//! must hear that its event runs before it hears from a sync's round that it is over.
//!
//! Only those who decided something take a ticket, and most syncs decide nothing. Nobody waits
//! here with the world's lock, a viewer's or a connection's held, nor while they carry decisions
//! out, so whoever is before them can always finish.

use std::sync::{
    Condvar, Mutex, MutexGuard,
    atomic::{AtomicU64, Ordering},
};

/// Hands out tickets and serves them in order.
#[derive(Debug, Default)]
pub(crate) struct Turnstile {
    /// The number of the next ticket.
    next: AtomicU64,
    /// The number served now.
    serving: Mutex<u64>,
    moved: Condvar,
}

impl Turnstile {
    /// The next ticket. Taken under the world's lock, which makes the tickets' order that of
    /// the decisions.
    pub(crate) fn ticket(&self) -> Ticket<'_> {
        Ticket {
            turnstile: self,
            number: self.next.fetch_add(1, Ordering::AcqRel),
        }
    }

    fn serving(&self) -> MutexGuard<'_, u64> {
        self.serving.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// A place in the order. Dropped, it lets the next one go, also when its holder failed.
#[derive(Debug)]
pub(crate) struct Ticket<'a> {
    turnstile: &'a Turnstile,
    number: u64,
}

impl Ticket<'_> {
    /// Waits until everyone before is done.
    pub(crate) fn wait(&self) {
        let mut serving = self.turnstile.serving();
        while *serving != self.number {
            serving = self
                .turnstile
                .moved
                .wait(serving)
                .unwrap_or_else(|e| e.into_inner());
        }
    }
}

impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        // One never waited for (its holder failed) must not be served before those before it.
        self.wait();
        *self.turnstile.serving() += 1;
        self.turnstile.moved.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn tickets_are_served_in_order_whoever_comes_first() {
        let turnstile = Turnstile::default();
        let tickets: Vec<_> = (0..50).map(|_| turnstile.ticket()).collect();
        let done = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            // The last ones start first.
            for (number, ticket) in tickets.into_iter().enumerate().rev() {
                let done = &done;
                scope.spawn(move || {
                    ticket.wait();
                    done.lock().unwrap().push(number);
                });
            }
        });
        let done = done.into_inner().unwrap();
        assert_eq!(done, (0..50).collect::<Vec<_>>());
    }

    #[test]
    fn what_threads_decided_under_one_lock_is_carried_out_in_that_order() {
        let turnstile = Turnstile::default();
        let (world, carried_out) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
        std::thread::scope(|scope| {
            for thread in 0..8 {
                let (turnstile, world, carried_out) = (&turnstile, &world, &carried_out);
                scope.spawn(move || {
                    for step in 0..500 {
                        let ticket = {
                            let mut world = world.lock().unwrap();
                            world.push((thread, step));
                            turnstile.ticket()
                        };
                        ticket.wait();
                        carried_out.lock().unwrap().push((thread, step));
                    }
                });
            }
        });
        let decided = world.into_inner().unwrap();
        assert_eq!(decided, carried_out.into_inner().unwrap());
    }

    #[test]
    fn a_ticket_whose_holder_failed_keeps_nobody_waiting_and_lets_nobody_past() {
        let turnstile = Turnstile::default();
        let (first, failed, last) = (turnstile.ticket(), turnstile.ticket(), turnstile.ticket());
        let (said, heard) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(move || drop(failed));
            scope.spawn(move || {
                last.wait();
                said.send("last").unwrap();
            });
            assert!(heard.try_recv().is_err(), "the first is not done");
            first.wait();
            drop(first);
        });
        assert_eq!(heard.recv(), Ok("last"));
    }
}
