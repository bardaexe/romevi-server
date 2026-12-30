// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's money the game was handed and has not shown yet: the game books it on its own
//! time, and it must not look like money the game gave or took by itself when it arrives. Pure.

use std::time::{Duration, Instant};

use super::keep::{Held, LANDING_WAIT};

/// How long money the game did not show within [`LANDING_WAIT`] may still arrive without being
/// told as the game's own. How late the game may be needs checking in the game.
pub(super) const LATE_FOR: Duration = Duration::from_secs(30);

/// A write of the server's cash or bank waiting to show in the game's money.
#[derive(Clone, Copy, Debug)]
pub(super) struct Landing {
    /// What the game will hold once it has booked the write.
    pub(super) expected: i64,
    /// What it held before.
    pub(super) from: i64,
    /// When it is no longer waited for.
    pub(super) until: Instant,
}

impl Landing {
    pub(super) fn new(from: i64, expected: i64, now: Instant) -> Self {
        Self {
            expected,
            from,
            until: now + LANDING_WAIT,
        }
    }

    /// What is still to come while the game holds `held`: nothing when it holds something the
    /// write alone cannot have made.
    fn rest(&self, held: i64) -> i64 {
        let (low, high) = (self.from.min(self.expected), self.from.max(self.expected));
        if (low..=high).contains(&held) {
            self.expected - held
        } else {
            0
        }
    }
}

/// How far the game's cash and bank may still move for writes that were waited for in vain.
#[derive(Debug, Default)]
pub(super) struct Late {
    cash: i64,
    bank: i64,
    until: Option<Instant>,
}

impl Late {
    /// The cash of `landing` was waited for long enough, or is no longer watched.
    pub(super) fn cash(&mut self, landing: Landing, held: i64, now: Instant) {
        self.forget_old(now);
        self.cash += landing.rest(held);
        self.until = Some(now + LATE_FOR);
    }

    /// The same for the bank.
    pub(super) fn bank(&mut self, landing: Landing, held: i64, now: Instant) {
        self.forget_old(now);
        self.bank += landing.rest(held);
        self.until = Some(now + LATE_FOR);
    }

    /// Whether cash the game was handed is still to come.
    pub(super) fn has_cash(&mut self, now: Instant) -> bool {
        self.forget_old(now);
        self.cash != 0
    }

    /// Whether the move from `known` to `held` is, in whole or in part, the server's own money
    /// arriving, and so nothing to tell. Money moved between cash and bank is the player's.
    pub(super) fn arrived(&mut self, known: Held, held: Held, now: Instant) -> bool {
        self.forget_old(now);
        let (cash, bank) = (held.cash - known.cash, held.bank - known.bank);
        if cash + bank == 0 {
            return false;
        }
        let cash = take(&mut self.cash, cash);
        let bank = take(&mut self.bank, bank);
        cash || bank
    }

    /// Whether something was still to come and is no longer waited for: true once.
    pub(super) fn ran_out(&mut self, now: Instant) -> bool {
        let waited = self.cash != 0 || self.bank != 0;
        self.forget_old(now);
        waited && self.cash == 0 && self.bank == 0
    }

    fn forget_old(&mut self, now: Instant) {
        if self.until.is_some_and(|until| now >= until) {
            *self = Self::default();
        }
    }
}

/// Whether `moved` goes the way of `coming`, which is then less by it.
fn take(coming: &mut i64, moved: i64) -> bool {
    if *coming == 0 || moved.signum() != coming.signum() {
        return false;
    }
    *coming = if moved.abs() >= coming.abs() {
        0
    } else {
        *coming - moved
    };
    true
}
