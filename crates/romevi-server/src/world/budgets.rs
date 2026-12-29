// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How many packets of each kind a game may send: about four times the most one sends in
//! ordinary play, as an average, with a burst for what a stalled connection delivers at once.
//!
//! The rates beside this (30 shots and 20 blast claims a second, 60 page calls, 30 reports) hold as
//! they did; these cover every kind that has none of its own.
use std::collections::BTreeMap;
use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::packet::ToServer;

use crate::config::{Setting, Value, place};
use crate::world::allowance::Allowance;
use crate::world::checks::Check;

/// The setting that says what a packet past its budget gets.
pub(crate) const BUDGET_CHECK: &str = "packet_budget_check";

/// The setting of the budgets.
pub(crate) const SETTINGS: &[Setting] = &[Setting::live(
    BUDGET_CHECK,
    place("world", "packet_budget_check"),
    Check::TAKES,
    Value::Word("log"),
    module_path!(),
)];

/// A kind of packets that share a budget: its name for the log, how many a second, and how many
/// at once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Budget {
    pub(crate) name: &'static str,
    pub(crate) per_second: f32,
    pub(crate) burst: f32,
}

const fn budget(name: &'static str, per_second: f32, burst: f32) -> Option<Budget> {
    Some(Budget {
        name,
        per_second,
        burst,
    })
}

/// The budget `packet` is counted against; none for one with a rate of its own, or that counts
/// only as the answer to something the server asked, once.
pub(crate) fn of(packet: &ToServer) -> Option<Budget> {
    match packet {
        // Rates of their own: `fights`, `blasts`, the script host and `guard`.
        ToServer::Shot { .. }
        | ToServer::Explosion(_)
        | ToServer::Projectile(_)
        | ToServer::Fire(_)
        | ToServer::Burning { .. }
        | ToServer::Hooks { .. }
        | ToServer::NuiCallback { .. }
        | ToServer::NuiReleased { .. }
        | ToServer::Report { .. }
        | ToServer::GuardNote { .. }
        | ToServer::ScriptEffect { .. }
        | ToServer::Spawned(_) => None,
        // Answers to what the server asked, each taken once.
        ToServer::NativeResult { .. }
        | ToServer::Done { .. }
        | ToServer::Failed { .. }
        | ToServer::LookMade { .. }
        | ToServer::PhotoPart(_)
        | ToServer::PhotoFailed(_)
        | ToServer::RecordStarted { .. }
        | ToServer::RecordRefused { .. }
        | ToServer::RecordEnded { .. }
        | ToServer::Model(_) => None,
        // One each time a player takes a car, a seat or a thing: a few a minute.
        ToServer::Propose { .. } => budget("vehicle.propose", 1.0, 10.0),
        ToServer::Seat { .. } | ToServer::Leave { .. } => budget("vehicle.seat", 2.0, 20.0),
        ToServer::Take { .. } => budget("pickup.take", 5.0, 40.0),
        ToServer::Sit { .. } => budget("player.sit", 2.0, 20.0),
        // At most ten a second, on a change of what they aim at.
        ToServer::Aim { .. } => budget("fight.aim", 40.0, 200.0),
        // Tuning through every station.
        ToServer::Radio { .. } => budget("vehicle.radio", 5.0, 40.0),
        // An alarm that went off near the player, said a few times until the views have it, and
        // the end of one: a few a minute.
        ToServer::Alarm { .. } => budget("vehicle.alarm", 1.0, 10.0),
        // What changes on the vehicles a game simulates: a whole street's when it takes them over.
        ToServer::Plate { .. } | ToServer::Condition { .. } | ToServer::Dirt { .. } => {
            budget("vehicle.state", 40.0, 400.0)
        }
        // Everything on a vehicle, once for a whole street and then when a shop changes one.
        ToServer::Fitted(_) => budget("vehicle.parts", 20.0, 400.0),
        // Each tank some fifty times until it is empty, and a whole street's once.
        ToServer::Fuel { .. } => budget("vehicle.fuel", 40.0, 400.0),
        // A pump takes seconds to fill a tank.
        ToServer::FilledUp { .. } => budget("vehicle.filled", 1.0, 10.0),
        // A station's Repair, bought now and then, said again while its answer is not there.
        ToServer::Repaired { .. } => budget("vehicle.repaired", 1.0, 10.0),
        // Asked again while a ped that rides has no seat.
        ToServer::RideSeat { .. } => budget("ped.ride", 10.0, 80.0),
        // A blast in a shop breaks everything on its shelves.
        ToServer::MapObject(_) => budget("map.object", 20.0, 200.0),
        // One for each ped's task that ends, of a whole street's.
        ToServer::TaskEnded { .. } => budget("ped.task", 40.0, 200.0),
        // A batch every half a second while the streets fill, and the looks of the copies.
        ToServer::Street { .. } => budget("street.propose", 8.0, 40.0),
        ToServer::Appearance { .. } => budget("street.appearance", 8.0, 40.0),
        // What an event's script makes, told in batches, and who gets into its vehicles.
        ToServer::EventReport(_) => budget("event.report", 8.0, 40.0),
        // Pools that ran full let many go at once.
        ToServer::Lost { .. } => budget("entity.lost", 10.0, 200.0),
        ToServer::MoneyMoved { .. } => budget("money.moved", 4.0, 40.0),
        // Each weapon once, and each type's total a few times a second.
        ToServer::AmmoType { .. } | ToServer::AmmoGained { .. } | ToServer::AmmoReport { .. } => {
            budget("ammo", 16.0, 200.0)
        }
        // A menu gone through with the key held down.
        ToServer::UiUsed { .. }
        | ToServer::UiMenuSelected { .. }
        | ToServer::UiMenuHighlighted { .. }
        | ToServer::UiMenuClosed { .. }
        | ToServer::UiDialogAnswer { .. }
        | ToServer::UiPauseSelected { .. }
        | ToServer::UiPauseChanged { .. }
        | ToServer::UiPauseOpened { .. }
        | ToServer::UiPauseClosed { .. }
        | ToServer::UiSwitcherOpened
        | ToServer::UiSwitcherClosed { .. } => budget("ui", 60.0, 240.0),
        ToServer::PhoneState { .. } | ToServer::PhoneEvent(_) | ToServer::PhoneAct(_) => {
            budget("phone", 20.0, 100.0)
        }
        ToServer::AssetsState(_) => budget("assets.state", 4.0, 20.0),
        // The player changes an answer in their launcher.
        ToServer::VoiceRecordable { .. } => budget("voice.recordable", 1.0, 10.0),
        // An open screen says so every five seconds.
        ToServer::ScreenUsed { .. } => budget("screen.used", 1.0, 10.0),
        // Each step of the loading screen and of the camera over the sky, as it comes.
        ToServer::SkyTold(_) => budget("sky.told", 4.0, 40.0),
        // Typed by hand, and wrong ones are limited besides (`identity::attempts`).
        ToServer::ConsoleSignIn { .. } => budget("console.sign_in", 1.0, 10.0),
        // Once a session each.
        ToServer::UiSupport(_)
        | ToServer::SkySupport { .. }
        | ToServer::UiSwitcherSupport { .. }
        | ToServer::PhoneSupport(_)
        | ToServer::PhoneAppsSupport { .. }
        | ToServer::ConsoleSupport { .. }
        | ToServer::Check { .. }
        | ToServer::PedSupport(_)
        | ToServer::FittedSupport
        | ToServer::Ended { .. } => budget("session", 1.0, 10.0),
    }
}

/// Whether the resources take `packet`, rather than the server itself.
pub(crate) fn for_resources(packet: &ToServer) -> bool {
    matches!(
        packet,
        ToServer::NuiCallback { .. }
            | ToServer::NuiReleased { .. }
            | ToServer::NativeResult { .. }
            | ToServer::Done { .. }
            | ToServer::Failed { .. }
            | ToServer::Report { .. }
            | ToServer::Ended { .. }
            | ToServer::Check { .. }
            | ToServer::UiUsed { .. }
            | ToServer::UiMenuSelected { .. }
            | ToServer::UiMenuHighlighted { .. }
            | ToServer::UiMenuClosed { .. }
            | ToServer::UiDialogAnswer { .. }
            | ToServer::UiPauseSelected { .. }
            | ToServer::UiPauseChanged { .. }
            | ToServer::UiPauseOpened { .. }
            | ToServer::UiPauseClosed { .. }
            | ToServer::UiSwitcherOpened
            | ToServer::UiSwitcherClosed { .. }
            | ToServer::UiSwitcherSupport { .. }
            | ToServer::UiSupport(_)
            | ToServer::PhoneSupport(_)
            | ToServer::PhoneState { .. }
            | ToServer::PhoneEvent(_)
            | ToServer::SkySupport { .. }
            | ToServer::SkyTold(_)
            | ToServer::PhoneAppsSupport { .. }
            | ToServer::PhoneAct(_)
            | ToServer::Spawned(_)
            | ToServer::LookMade { .. }
            | ToServer::AssetsState(_)
            | ToServer::PhotoPart(_)
            | ToServer::PhotoFailed(_)
            | ToServer::RecordStarted { .. }
            | ToServer::RecordRefused { .. }
            | ToServer::RecordEnded { .. }
            | ToServer::Model(_)
            | ToServer::ScreenUsed { .. }
    )
}

/// What is left of each player's budgets.
#[derive(Debug, Default)]
pub(crate) struct Budgets(BTreeMap<(PlayerId, &'static str), Allowance>);

impl Budgets {
    /// Count a packet of `player`'s against `budget` at `now`: whether it is within it.
    pub(crate) fn take(&mut self, player: PlayerId, budget: Budget, now: Instant) -> bool {
        self.0
            .entry((player, budget.name))
            .or_insert_with(|| Allowance::full(budget.burst, now))
            .take((budget.per_second, budget.burst), now)
    }

    /// `player` left: their budgets go.
    pub(crate) fn forget(&mut self, player: PlayerId) {
        self.0.retain(|(whose, _), _| *whose != player);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn each_player_and_kind_has_its_own_budget() {
        let start = Instant::now();
        let (one, two) = (PlayerId::new(1), PlayerId::new(2));
        let mut budgets = Budgets::default();
        let money = of(&ToServer::MoneyMoved { cash: 1, bank: 0 }).unwrap();
        let lost = of(&ToServer::Lost { entity: 1 }).unwrap();
        let mut taken = 0;
        while budgets.take(one, money, start) {
            taken += 1;
        }
        assert_eq!(taken, 40);
        assert!(budgets.take(one, lost, start) && budgets.take(two, money, start));
        // It comes back with time.
        let later = start + Duration::from_secs(1);
        for _ in 0..4 {
            assert!(budgets.take(one, money, later));
        }
        assert!(!budgets.take(one, money, later));
        budgets.forget(one);
        assert_eq!(budgets.0.len(), 1);
    }

    #[test]
    fn a_leave_and_a_seat_share_a_budget_and_a_shot_has_its_own_rate() {
        let seat = of(&ToServer::Seat { entity: 1, seat: 0 });
        assert_eq!(seat, of(&ToServer::Leave { entity: 1 }));
        assert_eq!(of(&ToServer::Burning { burning: true }), None);
        assert!(!for_resources(&ToServer::Leave { entity: 1 }));
        assert!(for_resources(&ToServer::UiUsed {
            id: 1,
            at: None,
            option: None
        }));
    }
}
