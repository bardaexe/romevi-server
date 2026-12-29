// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A connection one way: each datagram late by its own time, lost, or overtaken by the next.

/// Chance, the same every run.
pub(super) struct Chance(pub u64);

impl Chance {
    /// From 0 to 1.
    pub(super) fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// How a connection behaves, one way.
#[derive(Clone, Copy, Debug)]
pub(super) struct Line {
    pub name: &'static str,
    /// Milliseconds on the way at least, and how much more a datagram may take.
    pub delay: f64,
    pub jitter: f64,
    /// The share lost.
    pub loss: f64,
    /// Every this many milliseconds the line stands still for `stall` milliseconds.
    pub stall_every: f64,
    pub stall: f64,
}

pub(super) const HERE: Line = Line {
    name: "same PC",
    delay: 0.0,
    jitter: 1.0,
    loss: 0.0,
    stall_every: 0.0,
    stall: 0.0,
};
pub(super) const GOOD: Line = Line {
    name: "good, 30 ms",
    delay: 14.0,
    jitter: 3.0,
    ..HERE
};
/// About what the owner's friend had: 145 ms there and back.
pub(super) const FRIEND: Line = Line {
    name: "friend, 145 ms",
    delay: 66.0,
    jitter: 20.0,
    loss: 0.01,
    ..HERE
};
pub(super) const BAD: Line = Line {
    name: "bad, 145 ms",
    delay: 60.0,
    jitter: 60.0,
    loss: 0.05,
    stall_every: 4000.0,
    stall: 250.0,
};
/// A home's wireless: short, now and then late, a little lost.
pub(super) const WIRELESS: Line = Line {
    name: "wireless, 60 ms",
    delay: 25.0,
    jitter: 25.0,
    loss: 0.02,
    ..HERE
};

impl Line {
    /// When a datagram sent at `at` arrives; none when it is lost.
    pub(super) fn carry(&self, at: f64, chance: &mut Chance) -> Option<f64> {
        let (lost, late) = (chance.next() < self.loss, chance.next());
        let mut arrives = at + self.delay + self.jitter * late;
        if self.stall_every > 0.0 {
            let into = arrives.rem_euclid(self.stall_every);
            if into < self.stall {
                arrives += self.stall - into;
            }
        }
        (!lost).then_some(arrives)
    }
}
