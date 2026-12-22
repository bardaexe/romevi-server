// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The packet budgets as every way in asks for them (`crate::world::budgets`).
use romevi_session::PlayerId;
use romevi_session::packet::ToServer;

use crate::app::Hub;
use crate::world::budgets::{self, BUDGET_CHECK};
use crate::world::checks::Check;
use crate::world::decisions::Decisions;

impl Hub {
    /// Whether `packet` from `player`'s game goes on, as `packet_budget_check` says of one past
    /// its budget. One that does not is dropped; the connection stays.
    pub(crate) fn within_budget(&self, player: PlayerId, packet: &ToServer) -> bool {
        if budgets::of(packet).is_none() {
            return true;
        }
        let check = self
            .convars
            .read()
            .ok()
            .and_then(|convars| Check::parse(convars.get(BUDGET_CHECK)?))
            .unwrap_or_default();
        let mut decisions = Decisions::default();
        let now = self.moment().now;
        let goes_on =
            self.world(|world| world.within_budget(&mut decisions, (player, packet), check, now));
        self.dispatch(decisions);
        goes_on
    }
}
