// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A far teleport in stages, so the player never lands where the game has not loaded the ground
//! yet (and falls through the map): up above where they are, across to above the target while
//! the game loads it, down onto it once its ground is loaded, and let go once the ground around
//! them is. The body (the player, or the car they drive with everyone in it) is held still from
//! the start to the end. Each wait has a limit, so a trip always ends: at the target, loaded or
//! not.
//!
//! This is the plan alone, with the clock passed in: what to do ([`Step`]) at each stage, from
//! what the game says is loaded. `travel.rs` carries the steps out with the game's natives.

use std::time::{Duration, Instant};

/// A trip shorter than this (metres) goes straight there: the ground is near enough to be
/// loaded already.
pub(super) const NEAR: f32 = 150.0;
/// How high above the higher of its two ends a trip goes across (metres): above the tallest
/// buildings, so nothing is crossed on the way.
pub(super) const ABOVE: f32 = 300.0;
/// How long the body is held above where it was before it goes across.
pub(super) const RISE: Duration = Duration::from_secs(1);
/// The least time above the target before going down, even when its ground reads as loaded at
/// once: the game's first reading may be of the ground it had around the start.
pub(super) const CROSS_MIN: Duration = Duration::from_secs(1);
/// How long the game has to say the same before it is believed: a reading of loaded ground must
/// hold this long.
pub(super) const STEADY: Duration = Duration::from_millis(500);
/// The longest wait above the target for its ground; then the body goes down all the same.
pub(super) const LOAD_LIMIT: Duration = Duration::from_secs(15);
/// The longest wait on the target for the ground around the body; then it is let go.
pub(super) const LAND_LIMIT: Duration = Duration::from_secs(5);

/// What the game is asked to do with the body, or where to load.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Step {
    /// Hold the body still (or let it go).
    Freeze(bool),
    /// Put the body there.
    Place([f32; 3]),
    /// Load the world around there (`None`: around the player again).
    Focus(Option<[f32; 3]>),
    /// Load the ground's collision there.
    Collision([f32; 3]),
    /// Turn the body to this heading, in radians.
    Turn(f32),
}

/// Where a trip is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    /// Held above where the body was.
    Rising,
    /// Held above the target while its ground loads.
    Crossing,
    /// Held on the target until the ground around it is loaded.
    Landing,
}

/// What the game has to say for the next step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Asks {
    Nothing,
    /// Whether the ground's collision at the target is loaded.
    Target,
    /// Whether the ground's collision around the body is loaded.
    Body,
}

/// How a step left the trip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Progress {
    Going,
    /// Gone down to the target, the ground there read as loaded (or the wait ran out).
    Down {
        loaded: bool,
    },
    /// Let go on the target, the ground around it read as loaded (or the wait ran out).
    Landed {
        loaded: bool,
    },
}

/// One trip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Trip {
    pub to: [f32; 3],
    /// Which way the body faces once set down on the target, in radians; none keeps its way.
    pub heading: Option<f32>,
    /// How high the trip goes across.
    pub height: f32,
    pub stage: Stage,
    /// When this stage began.
    since: Instant,
    /// Since when the game has read the ground as loaded without a break.
    loaded_since: Option<Instant>,
}

/// Whether a teleport from `from` to `to` goes in stages.
pub(super) fn far(from: [f32; 3], to: [f32; 3]) -> bool {
    let distance = from
        .iter()
        .zip(to)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f32>()
        .sqrt();
    // A distance that is not a number goes in stages: the body is held until it is safe.
    distance.is_nan() || distance >= NEAR
}

/// A near teleport, at once: the body put at `to`, then turned to `heading` when there is one.
pub(super) fn near(to: [f32; 3], heading: Option<f32>) -> Vec<Step> {
    std::iter::once(Step::Place(to))
        .chain(heading.map(Step::Turn))
        .collect()
}

/// What lets the body go wherever the trip is: let go and load around the player again.
pub(super) fn release() -> Vec<Step> {
    vec![Step::Freeze(false), Step::Focus(None)]
}

impl Trip {
    /// Start a trip from `from` to `to`: the body held and put up above where it is, the world
    /// around the target loading. It is turned to `heading` when it is set down on the target.
    pub(super) fn start(
        from: [f32; 3],
        to: [f32; 3],
        heading: Option<f32>,
        now: Instant,
    ) -> (Self, Vec<Step>) {
        let height = from[2].max(to[2]) + ABOVE;
        let trip = Self {
            to,
            heading,
            height,
            stage: Stage::Rising,
            since: now,
            loaded_since: None,
        };
        let steps = vec![
            Step::Freeze(true),
            Step::Place([from[0], from[1], height]),
            Step::Focus(Some(to)),
        ];
        (trip, steps)
    }

    /// A spawn's arrival at `to`: the body held and put there, its ground loading; it lands
    /// (let go) once the ground around it reads as loaded, or at [`LAND_LIMIT`].
    pub(super) fn arrive(to: [f32; 3], now: Instant) -> (Self, Vec<Step>) {
        let trip = Self {
            to,
            heading: None,
            height: to[2],
            stage: Stage::Landing,
            since: now,
            loaded_since: None,
        };
        let steps = vec![Step::Freeze(true), Step::Place(to), Step::Collision(to)];
        (trip, steps)
    }

    /// What the game has to say for the next [`Trip::step`].
    pub(super) fn asks(&self) -> Asks {
        match self.stage {
            Stage::Rising => Asks::Nothing,
            Stage::Crossing => Asks::Target,
            Stage::Landing => Asks::Body,
        }
    }

    /// Whether the ground has read as loaded for [`STEADY`], with this frame's reading.
    fn steady(&mut self, loaded: bool, now: Instant) -> bool {
        if !loaded {
            self.loaded_since = None;
            return false;
        }
        let since = *self.loaded_since.get_or_insert(now);
        now.saturating_duration_since(since) >= STEADY
    }

    /// The next stage, from `now`.
    fn next(&mut self, stage: Stage, now: Instant) {
        self.stage = stage;
        self.since = now;
        self.loaded_since = None;
    }

    /// One frame of the trip: `loaded` is what the game said to [`Trip::asks`].
    pub(super) fn step(&mut self, now: Instant, loaded: bool) -> (Vec<Step>, Progress) {
        let waited = now.saturating_duration_since(self.since);
        let above = [self.to[0], self.to[1], self.height];
        match self.stage {
            Stage::Rising if waited >= RISE => {
                self.next(Stage::Crossing, now);
                (
                    vec![Step::Place(above), Step::Collision(self.to)],
                    Progress::Going,
                )
            }
            Stage::Rising => (Vec::new(), Progress::Going),
            Stage::Crossing => {
                let steady = self.steady(loaded, now);
                if (steady && waited >= CROSS_MIN) || waited >= LOAD_LIMIT {
                    self.next(Stage::Landing, now);
                    let steps = near(self.to, self.heading)
                        .into_iter()
                        .chain([Step::Collision(self.to)])
                        .collect();
                    return (steps, Progress::Down { loaded: steady });
                }
                (vec![Step::Collision(self.to)], Progress::Going)
            }
            Stage::Landing => {
                let steady = self.steady(loaded, now);
                if steady || waited >= LAND_LIMIT {
                    return (release(), Progress::Landed { loaded: steady });
                }
                (vec![Step::Collision(self.to)], Progress::Going)
            }
        }
    }
}
