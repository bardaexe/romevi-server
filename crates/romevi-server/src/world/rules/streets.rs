// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared streets (`crate::world::streets` holds the cells and the settling): the models
//! resources keep out, and the games' proposals settled and answered once the resources were
//! asked.
use std::collections::BTreeSet;

use romevi_session::entity::{Kind, status};
use romevi_session::order::{Appearances, Order, StreetAnswer};
use romevi_session::packet::{Ambient, MAX_APPEARANCES};
use romevi_session::resource::Event;
use romevi_session::{Error, PlayerId};
use serde_json::json;

use crate::world::decisions::Decisions;
use crate::world::entities::Refusal;
use crate::world::entities::known_models::ModelRules;
use crate::world::entities::limits::Limits;
use crate::world::roster::Requester;
use crate::world::streets::{Answer, Asked, STREET_ENTITY, appearances, settle, with_their_cars};
use crate::world::{Moment, World};

impl<L> World<L> {
    /// `SetStreetModelAllowed(model, allowed)` from `resource`: a model it keeps out of the
    /// streets, or lets back. `None`: every model it refused (it stopped).
    pub(crate) fn set_street_model_allowed(
        &mut self,
        resource: &str,
        model: Option<u64>,
        allowed: bool,
    ) {
        let models = &mut self.street_models;
        match (model, allowed) {
            (Some(model), false) => {
                models.entry(model).or_default().insert(resource.to_owned());
            }
            (Some(model), true) => {
                if let Some(refusers) = models.get_mut(&model) {
                    refusers.remove(resource);
                    if refusers.is_empty() {
                        models.remove(&model);
                    }
                }
            }
            (None, _) => models.retain(|_, refusers| {
                refusers.remove(resource);
                !refusers.is_empty()
            }),
        }
    }

    /// Whether a resource keeps `model` out of the streets.
    pub(crate) fn street_model_refused(&self, model: u64) -> bool {
        self.street_models.contains_key(&model)
    }

    /// `romevi:streetEntity` for each of `asked`'s proposals a resource has not refused by
    /// model or by a place kept clear already.
    pub(crate) fn street_events(&self, asked: &Asked) -> Vec<(u32, Event)> {
        asked
            .proposals
            .iter()
            .filter(|p| !self.street_model_refused(p.model) && !self.street_kept_clear(p))
            .filter_map(|p| {
                let kind = Kind::from_code(p.kind)?;
                let mut body = json!({
                    "model": p.model as i64,
                    "kind": kind.name(),
                    "position": p.position,
                });
                if kind == Kind::Vehicle {
                    body["parked"] = json!(p.flags & status::PARKED != 0);
                }
                if let Some((_, seat)) = p.seat {
                    body["seat"] = json!(seat);
                }
                let event = Event::new(STREET_ENTITY, vec![body]).ok()?;
                Some((p.reference, event))
            })
            .collect()
    }

    /// Settle `asked` once the resources answered: `cancelled` are the references a
    /// `romevi:streetEntity` handler cancelled. A model a resource refused with
    /// `SetStreetModelAllowed` is refused too, and so is a pedestrian on foot in a place a
    /// resource keeps clear (`Streets.AddClearZone`); a car goes with its people. The streets are
    /// at most as full as `limits`; a model the server does not know yet is taken as the owner's
    /// `models` say, and counted for the player. The game is answered with the order
    /// `streetAnswer`.
    pub(crate) fn settle_street(
        &mut self,
        asked: Asked,
        cancelled: &BTreeSet<u32>,
        (limits, models): (Limits, ModelRules),
        moment: Moment,
    ) -> Decisions {
        let mut refused: BTreeSet<u32> = cancelled.clone();
        refused.extend(
            asked
                .proposals
                .iter()
                .filter(|p| self.street_model_refused(p.model) || self.street_kept_clear(p))
                .map(|p| p.reference),
        );
        with_their_cars(&asked.proposals, &mut refused);
        let mut decisions = Decisions::default();
        let at = self
            .member_at(asked.player, asked.connection, moment.requires_spawn)
            .ok()
            .flatten()
            .filter(|_| limits.on());
        let mut unknown = BTreeSet::new();
        if at.is_some() {
            unknown = self.unknown_models(&mut decisions, &asked, &refused, (models, moment));
        }
        let kept: Vec<Ambient> = asked
            .proposals
            .iter()
            .filter(|p| !refused.contains(&p.reference) && !unknown.contains(&p.reference))
            .cloned()
            .collect();
        let mut answers = Vec::new();
        if !kept.is_empty() {
            answers = settle(
                &mut self.entities,
                asked.player,
                at,
                &kept,
                limits,
                moment.now,
            );
        }
        answers.extend(
            asked
                .proposals
                .iter()
                .filter(|p| refused.contains(&p.reference))
                .map(|p| Answer::Refused(p.reference, Refusal::Resource)),
        );
        let models = unknown.difference(&refused);
        answers.extend(models.map(|reference| Answer::Refused(*reference, Refusal::Model)));
        decisions.extend(street_answer(asked.player, answers));
        decisions
    }

    /// The proposals of `asked`, but the `refused`, whose model the server does not know and the
    /// owner's rules refuse, with the people in such a car. Each one's model is counted for the
    /// player, refused or not: that is how it becomes known.
    fn unknown_models(
        &mut self,
        decisions: &mut Decisions,
        asked: &Asked,
        refused: &BTreeSet<u32>,
        (models, moment): (ModelRules, Moment),
    ) -> BTreeSet<u32> {
        let mut unknown = BTreeSet::new();
        for proposal in &asked.proposals {
            if refused.contains(&proposal.reference) {
                continue;
            }
            self.see_model(decisions, asked.player, proposal.model);
            let whose = (asked.player, proposal.model);
            if self
                .model_known(decisions, whose, models, moment.now)
                .is_err()
            {
                unknown.insert(proposal.reference);
            }
        }
        with_their_cars(&asked.proposals, &mut unknown);
        unknown
    }

    /// `street.appearance` from `member`'s game: how the streets' own of its routing bucket
    /// among `ids` look, answered with the order `appearances`.
    pub(crate) fn street_appearance(
        &self,
        member: &Requester,
        ids: &[u32],
    ) -> Result<Decisions, Error> {
        if ids.is_empty() || ids.len() > MAX_APPEARANCES {
            return Err(Error::BadFrame);
        }
        let bucket = self.entities.bucket_of(member.id);
        let looks = appearances(&self.entities, bucket, ids);
        let mut decisions = Decisions::default();
        decisions.order([member.id], &Order::Appearances(Appearances { looks }));
        Ok(decisions)
    }
}

/// The answer to `player`'s proposals, to their game.
pub(crate) fn street_answer(player: PlayerId, answers: Vec<Answer>) -> Decisions {
    let (mut accepted, mut refused) = (Vec::new(), Vec::new());
    for answer in answers {
        match answer {
            Answer::Accepted(reference, id) => accepted.push((reference, id.get())),
            Answer::Refused(reference, code) => refused.push((reference, code as u32)),
        }
    }
    let mut decisions = Decisions::default();
    let order = Order::StreetAnswer(StreetAnswer { accepted, refused });
    decisions.order([player], &order);
    decisions
}
