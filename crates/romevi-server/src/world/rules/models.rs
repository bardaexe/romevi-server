// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The models games may bring into the shared world: those the server knows from the streets of
//! enough players (`crate::world::entities::known_models`), and those resources allow.
use std::time::Instant;

use romevi_session::PlayerId;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::Refusal;
use crate::world::entities::known_models::{MODEL_CHECK, ModelRules};

impl<L> World<L> {
    /// `Vehicle.SetProposalAllowed(model, allowed)` from `resource`: whether games may bring in
    /// vehicles of `model`; one a resource allows is known. `None`: every word of its (it
    /// stopped).
    pub(crate) fn set_proposal_allowed(&mut self, resource: &str, word: Option<(u64, bool)>) {
        match word {
            Some((model, allowed)) => {
                let words = self.proposal_models.entry(model).or_default();
                words.insert(resource.to_owned(), allowed);
            }
            None => self.proposal_models.retain(|_, words| {
                words.remove(resource);
                !words.is_empty()
            }),
        }
    }

    /// Whether a resource refuses vehicles of `model` that games bring in.
    pub(crate) fn proposal_refused(&self, model: u64) -> bool {
        self.proposal_models
            .get(&model)
            .is_some_and(|words| words.values().any(|allowed| !allowed))
    }

    /// `player`'s game has `model` in its own streets: kept in `decisions` when it is news.
    pub(super) fn see_model(&mut self, decisions: &mut Decisions, player: PlayerId, model: u64) {
        let account = self
            .seats
            .get(&player)
            .and_then(|seat| seat.account.as_ref());
        if let Some(account) = account
            && self.known_models.see(model, account)
        {
            decisions.models.push((model, account.clone()));
        }
    }

    /// Whether `player`'s game may bring `model` into the shared world; one the server does not
    /// know is said in `decisions`, and refused as the owner's `rules` say.
    pub(super) fn model_known(
        &mut self,
        decisions: &mut Decisions,
        (player, model): (PlayerId, u64),
        rules: ModelRules,
        now: Instant,
    ) -> Result<(), Refusal> {
        let allowed = self
            .proposal_models
            .get(&model)
            .is_some_and(|words| words.values().all(|allowed| *allowed));
        if allowed || self.known_models.known(model, rules.players) {
            return Ok(());
        }
        let detail = || format!("model {model:#018x}, which few players' games have");
        if self.found(decisions, player, (MODEL_CHECK, rules.check), detail, now) {
            return Err(Refusal::Model);
        }
        Ok(())
    }
}
