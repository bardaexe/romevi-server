// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where a following blip is drawn between the places the server tells (`blipMove`, about once a
//! second while its target has no copy in this game): it glides from where it was drawn to the
//! newest place over as long as the last two tells were apart, so it arrives about when the next
//! one comes. It runs one tell behind and never guesses ahead, so a target that stops is not
//! overshot. A step longer than [`JUMP`] (a teleport) is made at once.

use std::time::{Duration, Instant};

/// The shortest glide: two tells close together still move the blip over a few frames.
pub(super) const GLIDE_SHORTEST: Duration = Duration::from_millis(200);
/// The longest glide: a tell after a long silence does not crawl.
pub(super) const GLIDE_LONGEST: Duration = Duration::from_millis(1500);
/// A step longer than this, in metres, is a teleport: the blip is put there at once.
pub(super) const JUMP: f32 = 100.0;

/// A blip's way from where it was drawn to the newest place told.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Glide {
    from: [f32; 3],
    to: [f32; 3],
    /// When the newest place was told.
    started: Instant,
    over: Duration,
}

impl Glide {
    /// A blip that stands at `at`.
    pub(super) fn new(at: [f32; 3], now: Instant) -> Self {
        Self {
            from: at,
            to: at,
            started: now,
            over: GLIDE_SHORTEST,
        }
    }

    /// The newest place told.
    pub(super) fn to(&self) -> [f32; 3] {
        self.to
    }

    /// The server told a new place `at`; one that is not finite is ignored.
    pub(super) fn told(&mut self, at: [f32; 3], now: Instant) {
        if !at.iter().all(|value| value.is_finite()) {
            return;
        }
        let here = self.at(now);
        self.from = if distance(here, at) > JUMP { at } else { here };
        self.to = at;
        self.over = now
            .saturating_duration_since(self.started)
            .clamp(GLIDE_SHORTEST, GLIDE_LONGEST);
        self.started = now;
    }

    /// Whether the blip is at the newest place told by `now`.
    pub(super) fn arrived(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.started) >= self.over
    }

    /// Where the blip is drawn at `now`.
    pub(super) fn at(&self, now: Instant) -> [f32; 3] {
        let gone = now.saturating_duration_since(self.started).as_secs_f32();
        let share = (gone / self.over.as_secs_f32()).clamp(0.0, 1.0);
        std::array::from_fn(|axis| self.from[axis] + (self.to[axis] - self.from[axis]) * share)
    }
}

pub(super) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}
