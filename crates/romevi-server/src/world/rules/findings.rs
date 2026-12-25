// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a rule does when a game's report is outside its bounds (`crate::world::checks`).
use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::packet::ToServer;

use crate::world::World;
use crate::world::budgets::{self, BUDGET_CHECK};
use crate::world::checks::{Check, Finding};
use crate::world::decisions::Decisions;

/// The name [`World::unread`] says its lines under.
const UNREAD: &str = "message";

impl<L> World<L> {
    /// A message of `player`'s game that could not be read, or that nothing takes: the line to
    /// log, at most one a while for each player. No message is dropped without one.
    pub(crate) fn unread(&mut self, player: PlayerId, kind: &str, now: Instant) -> Option<Finding> {
        let detail = || format!("a message from their game was not understood: {kind}");
        self.findings.note(player, UNREAD, true, detail, now)
    }

    /// Whether a packet of `player`'s game goes on at `now`: within the budget of its kind, or
    /// past it while `check` does not refuse. One past it is said in `decisions`.
    pub(crate) fn within_budget(
        &mut self,
        decisions: &mut Decisions,
        (player, packet): (PlayerId, &ToServer),
        check: Check,
        now: Instant,
    ) -> bool {
        let Some(budget) = budgets::of(packet) else {
            return true;
        };
        if check == Check::Off || self.budgets.take(player, budget, now) {
            return true;
        }
        let detail = || format!("more {} packets than a game sends", budget.name);
        !self.found(decisions, player, (BUDGET_CHECK, check), detail, now)
    }

    /// `player`'s game reported something outside the bounds of `rule`, whose setting says
    /// `check`: said in `decisions` (nothing when it is off), and whether to refuse it.
    pub(crate) fn found(
        &mut self,
        decisions: &mut Decisions,
        player: PlayerId,
        (rule, check): (&'static str, Check),
        detail: impl FnOnce() -> String,
        now: Instant,
    ) -> bool {
        if check == Check::Off {
            return false;
        }
        let refused = check == Check::Refuse;
        let finding = self.findings.note(player, rule, refused, detail, now);
        decisions.findings.extend(finding);
        refused
    }
}
