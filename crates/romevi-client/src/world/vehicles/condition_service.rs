// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own Repair at a gas station, seen on a copy (`vehicle.repaired`): the decisions alone,
//! for the keeping of `super::condition`.
//!
//! While a station's Repair may have been bought for a car ([`serviced`]: the server's
//! `gas_stations` and `vehicle_repair_service` on, a station's thread running in this game, and
//! the local player in the car or within [`BESIDE`] of it), a copy that shows the views' broken
//! parts whole again, or whose engine and body health jumped to full, was repaired by the game's
//! service: this game says `vehicle.repaired` once and does not break its parts again for
//! [`ANSWER_WAIT`]. The server's answer is the views' repair count (the copy is then repaired
//! and broken as the views say, `super::condition`); with no answer the parts are broken again
//! as at any other time. Anywhere else nothing changes.
//!
//! Only the outcome is observed: no native of the service is known or hooked.

use std::time::{Duration, Instant};

use romevi_session::entity::FULL_HEALTH;
use romevi_session::features::Features;

/// The place type of the stations and the game system of their Repair, as the server names them.
const GAS_STATIONS: &str = "gas_stations";
const REPAIR_SERVICE: &str = "vehicle_repair_service";
/// How near the car the player stands to have bought its repair, in metres: as the server
/// judges it.
pub(super) const BESIDE: f32 = 12.0;
/// How long a copy said repaired is left whole for the server's answer.
pub(super) const ANSWER_WAIT: Duration = Duration::from_secs(3);
/// A rise of the engine's or the body's health larger than this, to full, is a repair: more than
/// a reading differs by from the next.
const HEALTH_RISE: f32 = 50.0;
/// A health this near [`FULL_HEALTH`] reads as full.
const FULL_ROUNDING: f32 = 1.0;

/// What the keeping does with a copy at a station.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Answer {
    /// As anywhere else: a part shown whole is broken again.
    Usual,
    /// Say that the station repaired it, and leave it whole.
    Say,
    /// Leave it whole: the server's answer is awaited.
    Wait,
}

/// One copy's repair at a station, as this game saw it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Service {
    /// When this game said `vehicle.repaired`, while the answer is awaited.
    asked: Option<Instant>,
    /// The engine and body health last read while it was serviced.
    health: Option<(f32, f32)>,
}

/// Whether the stations' Repair may be bought in this game now: the server's `features` have both
/// switches on, and a station's thread runs (`station_runs`). A server that does not name the
/// repair's is older and does not read `vehicle.repaired`: it is said nothing.
pub(super) fn open(features: Option<&Features>, station_runs: bool) -> bool {
    features.is_some_and(|features| {
        let repair = features.systems.get(REPAIR_SERVICE).copied();
        features.place(GAS_STATIONS) && repair == Some(true)
    }) && station_runs
}

/// Whether a car may have been repaired at a station for the local player: it is `open`, and they
/// sit in it (`driven`) or stand `away` metres from it, within [`BESIDE`].
pub(super) fn serviced(open: bool, driven: bool, away: Option<f32>) -> bool {
    open && (driven || away.is_some_and(|away| away <= BESIDE))
}

impl Service {
    /// The keeping's check of a copy: `serviced` as [`serviced`] says, `mended` whether it shows
    /// a broken part of the views whole, `health` its engine and body health as read now (none
    /// while it is not serviced).
    pub(super) fn answer(
        &mut self,
        serviced: bool,
        (mended, health): (bool, Option<(f32, f32)>),
        now: Instant,
    ) -> Answer {
        if !serviced {
            *self = Self::default();
            return Answer::Usual;
        }
        let rose = self.rose(health);
        match self.asked {
            Some(at) if now.saturating_duration_since(at) < ANSWER_WAIT => Answer::Wait,
            Some(_) => {
                // No answer: the server did not take it.
                self.asked = None;
                Answer::Usual
            }
            None if mended || rose => {
                self.asked = Some(now);
                Answer::Say
            }
            None => Answer::Usual,
        }
    }

    /// Whether the health jumped to full since the last reading; `health` is kept for the next.
    fn rose(&mut self, health: Option<(f32, f32)>) -> bool {
        let Some((engine, body)) = health else {
            return false;
        };
        let before = self.health.replace((engine, body));
        let full = |health: f32| health >= FULL_HEALTH - FULL_ROUNDING;
        before.is_some_and(|(was_engine, was_body)| {
            full(engine)
                && full(body)
                && (engine - was_engine > HEALTH_RISE || body - was_body > HEALTH_RISE)
        })
    }
}
