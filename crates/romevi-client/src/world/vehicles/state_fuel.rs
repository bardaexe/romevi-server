// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What is in a copy's tank, a part of the vehicles' state step (`super::state`): the decisions
//! alone, over [`Workshop`]. The server holds each tank's level and the views carry it (protocol 42);
//! this game only says what it sees, and shows what the server has.
//!
//! Every [`FUEL_EVERY`], per copy:
//!
//! - **Another game simulates it:** the copy gets the views' level when it is not the one put on it
//!   last. So does a copy this game starts to simulate: it goes on from the server's level.
//! - **This game simulates it:** when the views' level changed to one this game did not say, it is
//!   put on. Otherwise the tank is read. It is said (`vehicle.fuel`) while the views have no level,
//!   when it fell by [`FUEL_REPORT_STEPS`] from theirs, and when it ran empty.
//! - **The tank rose above the views' level** and no longer rises: the player filled it up. That is
//!   said once (`vehicle.filled`). The server takes it, and the views have the new level, or the
//!   order `tank` puts the old one back (`super::tank`).

use std::time::{Duration, Instant};

use romevi_session::fuel::{fuel_level, fuel_steps};
use romevi_session::packet::ToServer;

use super::state::{Car, REPORT_AGAIN, SETTLE, Workshop};

/// How often the copies' tanks are looked at: they empty slowly.
pub(super) const FUEL_EVERY: Duration = Duration::from_secs(2);
/// How far the level must fall below the views' before it is said, in the views' steps: a full tank
/// is said fifty times until it is empty.
const FUEL_REPORT_STEPS: u8 = 4;
/// How far above the views' level is a fill-up, in the views' steps: more than rounding.
const FILLED_STEPS: u8 = 2;
/// A fill-up without an answer is said again after this.
const FILLED_AGAIN: Duration = Duration::from_secs(10);

/// A copy's tank as the game has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TankReading {
    /// How full it is, 0.0 to 1.0.
    pub(super) level: f32,
    /// What it takes when it is empty, in litres.
    pub(super) litres: u16,
}

/// What this game did with one copy's tank, in the views' steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Fuel {
    /// This game simulated the copy when it was looked at last.
    simulated: bool,
    /// The level the views last carried.
    seen: Option<u8>,
    /// The level this game last put on the copy, and when.
    put: Option<(u8, Instant)>,
    /// What was read last.
    read: Option<u8>,
    /// What this game last said, and when; a fill-up apart.
    reported: Option<(u8, Instant)>,
    filled: Option<(u8, Instant)>,
}

/// Whether `level` was `said` less than `within` ago.
fn just_said(
    said: Option<(u8, Instant)>,
    level: Option<u8>,
    within: Duration,
    now: Instant,
) -> bool {
    said.is_some_and(|(said, at)| {
        level.is_none_or(|level| said == level) && now.saturating_duration_since(at) < within
    })
}

impl Fuel {
    /// The level to put on the copy now, if one: the module's rules.
    fn next_put(&mut self, car: &Car) -> Option<u8> {
        let view = car.view.fuel;
        let changed = std::mem::replace(&mut self.seen, view) != view;
        let taken_over = !std::mem::replace(&mut self.simulated, car.simulating) && car.simulating;
        let ours = [self.reported, self.filled]
            .into_iter()
            .flatten()
            .any(|(said, _)| Some(said) == view);
        let wanted = if car.simulating {
            taken_over || (changed && !ours)
        } else {
            self.put.map(|(put, _)| put) != view
        };
        view.filter(|_| wanted)
    }
}

/// One copy's tank: put right, or read and said. What to say, if anything.
pub(super) fn fuel(
    workshop: &mut impl Workshop,
    car: &Car,
    kept: &mut Fuel,
    now: Instant,
) -> Option<ToServer> {
    if let Some(level) = kept.next_put(car) {
        workshop.set_fuel(car.guid, fuel_level(level));
        kept.put = Some((level, now));
        kept.read = None;
        return None;
    }
    if !car.simulating || just_said(kept.put, None, SETTLE, now) {
        return None;
    }
    let tank = workshop.tank(car.guid)?;
    let level = fuel_steps(tank.level)?;
    let before = kept.read.replace(level);
    let report = |kept: &mut Fuel| {
        if just_said(kept.reported, Some(level), REPORT_AGAIN, now) {
            return None;
        }
        kept.reported = Some((level, now));
        Some(ToServer::Fuel {
            entity: car.id.get(),
            level: tank.level,
            litres: tank.litres,
        })
    };
    let Some(view) = car.view.fuel else {
        return report(kept);
    };
    if level >= view.saturating_add(FILLED_STEPS) {
        let rises = before.is_none_or(|before| level > before);
        if rises || just_said(kept.filled, None, FILLED_AGAIN, now) {
            return None;
        }
        kept.filled = Some((level, now));
        return Some(ToServer::FilledUp {
            entity: car.id.get(),
            level: tank.level,
        });
    }
    let fell = view.saturating_sub(level) >= FUEL_REPORT_STEPS || (level == 0 && view != 0);
    fell.then(|| report(kept)).flatten()
}
