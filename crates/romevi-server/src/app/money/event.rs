// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Cash of the game's own street events.

use romevi_session::PlayerId;

use crate::app::Hub;
use crate::world::money::{Answer, Cause, Change, Gained, Proposal, Purse};

impl Hub {
    /// Cash the game handed out to a player who takes part in one of its street events is that
    /// event's: cut to what the owner's limit leaves beside the gains that still wait. None when
    /// nothing is left, and the change is refused.
    pub(super) fn of_event(&self, mut proposal: Proposal) -> Option<Proposal> {
        let (Cause::Gain, Change::Add(Purse::Cash, amount)) = (proposal.cause, proposal.change)
        else {
            return Some(proposal);
        };
        let Some(reward) = self.event_reward(PlayerId::new(proposal.player), amount) else {
            return Some(proposal);
        };
        if reward.allowed == 0 {
            let _ = self.settle_money(proposal, Answer::REFUSED);
            return None;
        }
        proposal.change = Change::Add(Purse::Cash, reward.allowed);
        proposal.event = Some(Gained {
            event: reward.event,
            total: reward.total,
        });
        Some(proposal)
    }
}
