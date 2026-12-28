// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How fast a street car's driver is told to drive about. A car this game takes over from another
//! keeps about the speed it had (traffic on a fast road would otherwise brake hard at every
//! handover), held to [`FASTEST_CRUISE`]. One that then stays slow for a while (it left the fast
//! road, or stands in a queue) is told the ordinary speed again, so it does not carry a fast
//! road's speed into town. Plain code: the clock is passed in.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::entity::EntityId;

use super::answers::WANDER_SPEED;

/// The fastest a driver taken over is told to drive about, in metres a second (about 120 km/h).
/// A choice of ours, not a value of the game: fast enough for a highway, slow enough that the
/// game's careful driving still keeps to its lane.
pub(super) const FASTEST_CRUISE: f32 = 33.0;

/// A car given more than [`WANDER_SPEED`] that goes slower than this, in metres a second, is
/// slowing down.
pub(super) const SLOWED_BELOW: f32 = 14.0;

/// A car slower than [`SLOWED_BELOW`] for this long is told the ordinary speed again.
pub(super) const SLOWED_FOR: Duration = Duration::from_secs(5);

/// The speed a driver is told when this game takes their car over, from the car's shared
/// `velocity` (metres a second): the speed it had, held between [`WANDER_SPEED`] and
/// [`FASTEST_CRUISE`]. A velocity that is not a number gives the ordinary speed.
pub(super) fn cruise_at_handover(velocity: [f32; 3]) -> f32 {
    let speed = length(velocity);
    if !speed.is_finite() {
        return WANDER_SPEED;
    }
    speed.clamp(WANDER_SPEED, FASTEST_CRUISE)
}

fn length(velocity: [f32; 3]) -> f32 {
    velocity.iter().map(|part| part * part).sum::<f32>().sqrt()
}

/// The street cars this game's drivers were told more than [`WANDER_SPEED`] for, by shared
/// entity, with since when each has been slower than [`SLOWED_BELOW`].
#[derive(Default)]
pub(super) struct Pace {
    cruising: BTreeMap<EntityId, Option<Instant>>,
}

impl Pace {
    /// The driver of `car` was told `speed`: watched when it is more than the ordinary speed.
    pub(super) fn given(&mut self, car: EntityId, speed: f32) {
        if speed > WANDER_SPEED {
            self.cruising.insert(car, None);
        } else {
            self.cruising.remove(&car);
        }
    }

    /// Whether `car`, going `velocity` at `now`, has been slow for [`SLOWED_FOR`]: true once, and
    /// the car is forgotten (its driver is to be told the ordinary speed). A velocity that is not
    /// a number tells nothing.
    pub(super) fn slowed(&mut self, car: EntityId, velocity: [f32; 3], now: Instant) -> bool {
        let Some(since) = self.cruising.get_mut(&car) else {
            return false;
        };
        let speed = length(velocity);
        if !speed.is_finite() {
            return false;
        }
        if speed >= SLOWED_BELOW {
            *since = None;
            return false;
        }
        let slow_since = *since.get_or_insert(now);
        if now.saturating_duration_since(slow_since) < SLOWED_FOR {
            return false;
        }
        self.cruising.remove(&car);
        true
    }

    /// Only the cars still `driven` by this game's drivers are kept.
    pub(super) fn keep(&mut self, driven: &BTreeSet<EntityId>) {
        self.cruising.retain(|car, _| driven.contains(car));
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.cruising.is_empty()
    }
}
