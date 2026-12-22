// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A fill-up at one of the game's gas stations, as the game that simulates the vehicle reports
//! it (`vehicle.filled`): how full the tank was and is, and what the game took for it.
//!
//! The game fills and pays by itself, so the report comes after. The server judges the two as one:
//! a report from another game than the vehicle's, a level that did not rise or a price that is
//! none is refused here; the price is then put to the resources and the balances
//! (`app::money::fill_up`). Refused, the tank goes back to what it held.
use romevi_session::Order;
use romevi_session::entity::EntityId;
use romevi_session::order::Tank;
use serde_json::json;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::money::FillUp;
use crate::world::roster::Requester;
use crate::world::vehicles::{FILLED_UP, event};
use romevi_session::PlayerId;

impl FillUp {
    /// The word to `player`'s game that the tank holds again what it held before.
    pub(crate) fn taken_back(&self, player: PlayerId) -> Decisions {
        let mut decisions = Decisions::default();
        let level = if self.from.is_finite() {
            self.from.clamp(0.0, 1.0)
        } else {
            0.0
        };
        decisions.order(
            [player],
            &Order::Tank(Tank {
                entity: self.vehicle,
                level,
            }),
        );
        decisions
    }

    /// The resources are told (`Vehicle.OnFilledUp`), with `player` its source.
    pub(crate) fn told(&self, player: PlayerId) -> Decisions {
        let mut decisions = Decisions::default();
        let body = json!({
            "vehicle": self.vehicle,
            "from": self.from,
            "to": self.to,
            "cost": self.cost(),
        });
        decisions
            .resources
            .extend(event(FILLED_UP, body).map(|event| (player.get(), event)));
        decisions
    }
}

impl<L> World<L> {
    /// Whether `fill` is `member`'s to report: a fill-up of a shared vehicle their game
    /// simulates.
    pub(crate) fn may_fill(&self, member: &Requester, fill: &FillUp) -> bool {
        let vehicle: Option<EntityId> = self.simulated_by(member, fill.vehicle);
        fill.valid() && vehicle.is_some_and(|id| self.vehicle_state(id).is_some())
    }
}
