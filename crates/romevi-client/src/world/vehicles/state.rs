// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server keeps of each shared vehicle for every game to show (protocol 28), put on this
//! game's copies: the engine lock. The decisions alone, over [`Workshop`] (the game's natives,
//! `state_game`; the tests give a fake).
//!
//! **Engine lock.** A locked copy has the game's "cannot start" flag set
//! (`_SET_VEHICLE_CAN_START_ENGINE`) and its engine turned off with "no auto start"
//! (`SET_VEHICLE_ENGINE_ON`), in every game, on every copy. While locked it is watched every
//! [`CHECK_EVERY`]: an engine that runs anyway is stopped again, and counted. Unlocked, the flag
//! is cleared and "no auto start" with it; the engine stays off until the driver starts it. All
//! three at once, because only the watch is certain without the game: what the flag holds off
//! is still to be seen in the game.
//!
//! A copy made again (another game entity for the same vehicle) starts over.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::entity::{EntityId, VehicleDetail};
use romevi_session::packet::ToServer;

/// How often a locked engine is looked at.
pub(super) const CHECK_EVERY: Duration = Duration::from_millis(250);

/// The game's vehicle natives this module calls; the tests give a fake.
pub(super) trait Workshop {
    /// Whether the copy's engine runs (`GET_IS_VEHICLE_ENGINE_RUNNING`).
    fn engine_running(&mut self, car: u128) -> bool;
    /// The copy cannot start, and its engine is off with "no auto start".
    fn lock_engine(&mut self, car: u128);
    /// The copy can start again, its engine off without "no auto start".
    fn unlock_engine(&mut self, car: u128);
}

/// One shared vehicle's copy as this step sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Car {
    pub(super) id: EntityId,
    /// The game entity of the copy.
    pub(super) guid: u128,
    /// What the views carry of it.
    pub(super) view: VehicleDetail,
}

/// What this game did with one copy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Kept {
    /// The copy it was done to; another starts over.
    guid: u128,
    /// The engine lock this game last put on the copy.
    locked: Option<bool>,
}

/// What this game did with every copy, and when it last looked.
#[derive(Debug, Default)]
pub(super) struct States {
    cars: BTreeMap<EntityId, Kept>,
    engine_checked: Option<Instant>,
    /// Starts of a locked engine this game stopped.
    pub(super) starts_stopped: u32,
}

/// Whether `every` passed since `last`, which then becomes `now`.
fn due(last: &mut Option<Instant>, every: Duration, now: Instant) -> bool {
    let due = last.is_none_or(|at| now.saturating_duration_since(at) >= every);
    if due {
        *last = Some(now);
    }
    due
}

impl States {
    /// The copies' state looked at: the engine lock every [`CHECK_EVERY`]. Copies not among
    /// `cars` are forgotten. What to tell the server, if anything.
    pub(super) fn step(
        &mut self,
        workshop: &mut impl Workshop,
        cars: &[Car],
        now: Instant,
    ) -> Vec<ToServer> {
        self.cars
            .retain(|id, _| cars.iter().any(|car| car.id == *id));
        for car in cars {
            let kept = self.cars.entry(car.id).or_default();
            if kept.guid != car.guid {
                *kept = Kept {
                    guid: car.guid,
                    ..Kept::default()
                };
            }
        }
        if due(&mut self.engine_checked, CHECK_EVERY, now) {
            for car in cars {
                self.engine(workshop, car);
            }
        }
        Vec::new()
    }

    /// The engine lock of one copy: put on when it becomes locked, watched while it is, and
    /// taken off when it is unlocked.
    fn engine(&mut self, workshop: &mut impl Workshop, car: &Car) {
        let Some(kept) = self.cars.get_mut(&car.id) else {
            return;
        };
        let locked = car.view.engine_locked;
        match (kept.locked, locked) {
            (Some(true), true) => {
                if workshop.engine_running(car.guid) {
                    workshop.lock_engine(car.guid);
                    self.starts_stopped += 1;
                    if self.starts_stopped.is_power_of_two() {
                        tracing::info!("engine lock: {} starts stopped", self.starts_stopped);
                    }
                }
            }
            (_, true) => workshop.lock_engine(car.guid),
            (Some(true), false) => workshop.unlock_engine(car.guid),
            (_, false) => {}
        }
        kept.locked = Some(locked);
    }
}
