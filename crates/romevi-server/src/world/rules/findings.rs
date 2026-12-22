// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a rule does when a game's report is outside its bounds (`crate::world::checks`).
use std::time::Instant;

use romevi_session::PlayerId;

use crate::world::World;
use crate::world::checks::Check;
use crate::world::decisions::Decisions;

impl<L> World<L> {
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
