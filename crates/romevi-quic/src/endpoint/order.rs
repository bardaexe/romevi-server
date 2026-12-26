// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The endpoint's locks and the one order they are taken in, so that no two threads can wait for
//! each other. A build with debug assertions checks the order at every lock and panics at the
//! first that breaks it, whether or not another thread was there to wait for.

use std::{
    io,
    ops::{Deref, DerefMut},
    sync::{Condvar, Mutex, MutexGuard},
    time::Instant,
};

/// What a lock is around. A thread takes one only while it holds none of the same rank or of a
/// later one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Rank {
    /// One connection.
    Connection,
    /// Which connection a packet belongs to, and what all connections share.
    Routing,
    /// A queue, an inbox, a set of timers: held for a push or a pop.
    Small,
}

/// A mutex with its place in the order.
#[derive(Debug)]
pub(crate) struct Ordered<T> {
    rank: Rank,
    inner: Mutex<T>,
}

/// An [`Ordered`] mutex, held.
pub(crate) struct Held<'a, T> {
    guard: MutexGuard<'a, T>,
    place: Place,
}

impl<T> Ordered<T> {
    pub(crate) const fn new(rank: Rank, value: T) -> Self {
        Self {
            rank,
            inner: Mutex::new(value),
        }
    }

    /// The value, locked. A thread that panicked with it held leaves it usable.
    pub(crate) fn lock(&self) -> Held<'_, T> {
        let place = Place::take(self.rank);
        Held {
            guard: self
                .inner
                .lock()
                .unwrap_or_else(|poison| poison.into_inner()),
            place,
        }
    }
}

impl<'a, T> Held<'a, T> {
    /// Lets the lock go and sleeps until `condvar` is notified (or for no reason at all), or
    /// until `deadline`, when that is an error.
    pub(crate) fn wait(self, condvar: &Condvar, deadline: Option<Instant>) -> io::Result<Self> {
        let Some(deadline) = deadline else {
            return Ok(self.sleep(condvar, None));
        };
        if Instant::now() >= deadline {
            return Err(super::deadline_passed());
        }
        Ok(self.sleep(condvar, Some(deadline)))
    }

    /// [`Held::wait`] whose end is no error: until notified, until `until`, or a little less.
    pub(crate) fn sleep(self, condvar: &Condvar, until: Option<Instant>) -> Self {
        let Self { guard, place } = self;
        let rank = place.rank();
        drop(place);
        let guard: MutexGuard<'a, T> = match until {
            None => condvar
                .wait(guard)
                .unwrap_or_else(|poison| poison.into_inner()),
            Some(until) => {
                let left = until.saturating_duration_since(Instant::now());
                condvar
                    .wait_timeout(guard, left)
                    .unwrap_or_else(|poison| poison.into_inner())
                    .0
            }
        };
        Self {
            guard,
            place: Place::take(rank),
        }
    }
}

impl<T> Deref for Held<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T> DerefMut for Held<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.guard
    }
}

#[cfg(debug_assertions)]
thread_local! {
    /// The ranks this thread holds, in the order it took them.
    static HOLDS: std::cell::RefCell<Vec<Rank>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A lock's place among those its thread holds; given back when dropped.
struct Place(Rank);

impl Place {
    fn take(rank: Rank) -> Self {
        #[cfg(debug_assertions)]
        HOLDS.with_borrow_mut(|holds| {
            assert!(
                holds.iter().all(|held| *held < rank),
                "a {rank:?} lock taken while holding {holds:?}: two threads could wait for each other"
            );
            holds.push(rank);
        });
        Self(rank)
    }

    fn rank(&self) -> Rank {
        self.0
    }
}

#[cfg(debug_assertions)]
impl Drop for Place {
    fn drop(&mut self) {
        HOLDS.with_borrow_mut(|holds| {
            if let Some(at) = holds.iter().rposition(|held| *held == self.0) {
                holds.remove(at);
            }
        });
    }
}

/// Fails (with debug assertions) when this thread holds any of the endpoint's locks: before the
/// application is called.
#[cfg(any(feature = "server", test))]
pub(crate) fn holds_nothing() {
    #[cfg(debug_assertions)]
    HOLDS.with_borrow(|holds| {
        assert!(
            holds.is_empty(),
            "the application called with {holds:?} held"
        );
    });
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    #[test]
    fn locks_are_taken_in_one_order_only() {
        let connection = Ordered::new(Rank::Connection, 1);
        let other = Ordered::new(Rank::Connection, 2);
        let routing = Ordered::new(Rank::Routing, 3);
        let small = Ordered::new(Rank::Small, 4);
        let refused =
            |lock: &Ordered<i32>| catch_unwind(AssertUnwindSafe(|| *lock.lock())).is_err();
        {
            let _connection = connection.lock();
            assert!(refused(&other), "two connections");
            let _routing = routing.lock();
            assert!(refused(&connection), "back to a connection");
            assert_eq!(*small.lock(), 4);
        }
        // One refused left nothing behind, nor did the ones let go.
        holds_nothing();
        let _small = small.lock();
        assert!(refused(&routing));
        assert!(catch_unwind(holds_nothing).is_err());
    }

    #[test]
    fn a_thread_that_sleeps_on_a_lock_does_not_hold_it() {
        let small = Ordered::new(Rank::Small, 0);
        let nobody = Condvar::new();
        let held = small.lock().sleep(&nobody, Some(Instant::now()));
        assert!(held.wait(&nobody, Some(Instant::now())).is_err());
        holds_nothing();
    }
}
