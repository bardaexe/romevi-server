// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared streets, the hub's side (`world::streets` holds the cells and the settling): the
//! models resources keep out, the owner's limits, and the games' proposals put to the
//! resources, settled and answered.
use std::collections::BTreeSet;
use std::time::Instant;

use romevi_session::entity::{Kind, status};
use romevi_session::packet::{Ambient, MAX_APPEARANCES, MAX_STREET_PROPOSALS};
use romevi_session::resource::Event;
use romevi_session::{Error, PlayerId};
use serde_json::json;

use crate::app::{Hub, Requester};
use crate::world::decisions::Decisions;
use crate::world::entities::Refusal;
use crate::world::entities::limits::Limits;
use crate::world::streets::{
    ANSWER, APPEARANCE, Answer, Asked, DEFAULT_CELL_PEDS, DEFAULT_CELL_VEHICLES,
    DEFAULT_PLAYER_PEDS, DEFAULT_PLAYER_VEHICLES, STREET_ENTITY, appearances, settle,
    with_their_cars,
};

impl Hub {
    /// `SetStreetModelAllowed(model, allowed)` from `resource`: a model it keeps out of the
    /// streets, or lets back. `None`: every model it refused (it stopped).
    pub(crate) fn set_street_model_allowed(
        &self,
        resource: &str,
        model: Option<u64>,
        allowed: bool,
    ) {
        let mut models = self.street_models.lock().unwrap_or_else(|e| e.into_inner());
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
        self.street_models
            .lock()
            .is_ok_and(|models| models.contains_key(&model))
    }

    /// `romevi:streetEntity` for each of `asked`'s proposals a resource has not refused by
    /// model already.
    pub(crate) fn street_events(&self, asked: &Asked) -> Vec<(u32, Event)> {
        asked
            .proposals
            .iter()
            .filter(|p| !self.street_model_refused(p.model))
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

    /// How full the streets may be: the owner's limits, scaled by the population they set.
    pub(crate) fn street_limits(&self) -> Limits {
        let world = self.world_settings();
        let read = |name: &str, default: u16| {
            self.convars
                .read()
                .ok()
                .and_then(|convars| convars.get(name)?.trim().parse::<u16>().ok())
                .unwrap_or(default)
        };
        let scaled = |n: u16, by: f32| (f32::from(n) * by).round() as u16;
        Limits {
            cell_peds: scaled(read("street_cell_peds", DEFAULT_CELL_PEDS), world.crowd),
            cell_vehicles: scaled(
                read("street_cell_vehicles", DEFAULT_CELL_VEHICLES),
                world.traffic,
            ),
            player_peds: read("street_player_peds", DEFAULT_PLAYER_PEDS),
            player_vehicles: read("street_player_vehicles", DEFAULT_PLAYER_VEHICLES),
            closed: false,
        }
    }

    /// `street.propose` from `member`'s game: put to the resources (`romevi:streetEntity`, each
    /// one a hook may refuse), then settled and answered `romevi:street`.
    pub(crate) fn propose_street(
        &self,
        member: &Requester,
        proposals: &[Ambient],
    ) -> Result<(), Error> {
        if proposals.is_empty() || proposals.len() > MAX_STREET_PROPOSALS {
            return Err(Error::BadFrame);
        }
        let asked = Asked {
            player: member.id,
            connection: member.connection,
            proposals: proposals.to_vec(),
        };
        match self.resources.get() {
            Some(service) => {
                if let Err(asked) = service.street(asked) {
                    let busy = asked
                        .proposals
                        .iter()
                        .map(|p| Answer::Refused(p.reference, Refusal::Busy))
                        .collect();
                    self.answer_street(asked.player, busy);
                }
            }
            None => self.settle_street(asked, &BTreeSet::new()),
        }
        Ok(())
    }

    /// Settle `asked` once the resources answered: `cancelled` are the references a
    /// `romevi:streetEntity` handler cancelled. A model a resource refused with
    /// `SetStreetModelAllowed` is refused too, and a car goes with its people.
    pub(crate) fn settle_street(&self, asked: Asked, cancelled: &BTreeSet<u32>) {
        let limits = self.street_limits();
        let mut refused: BTreeSet<u32> = cancelled.clone();
        refused.extend(
            asked
                .proposals
                .iter()
                .filter(|p| self.street_model_refused(p.model))
                .map(|p| p.reference),
        );
        with_their_cars(&asked.proposals, &mut refused);
        let kept: Vec<Ambient> = asked
            .proposals
            .iter()
            .filter(|p| !refused.contains(&p.reference))
            .copied()
            .collect();
        let mut answers = Vec::new();
        if !kept.is_empty() {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let at = lobby
                .member_at(asked.player, asked.connection, self.requires_spawn())
                .ok()
                .flatten()
                .filter(|_| limits.on());
            let now = Instant::now();
            answers = settle(&mut lobby.entities, asked.player, at, &kept, limits, now);
        }
        answers.extend(
            asked
                .proposals
                .iter()
                .filter(|p| refused.contains(&p.reference))
                .map(|p| Answer::Refused(p.reference, Refusal::Resource)),
        );
        self.answer_street(asked.player, answers);
    }

    /// `street.appearance` from `member`'s game: how the streets' own of its routing bucket
    /// among `ids` look, answered `romevi:appearance`.
    pub(crate) fn street_appearance(&self, member: &Requester, ids: &[u32]) -> Result<(), Error> {
        if ids.is_empty() || ids.len() > MAX_APPEARANCES {
            return Err(Error::BadFrame);
        }
        let looks = {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let bucket = lobby.entities.bucket_of(member.id);
            appearances(&lobby.entities, bucket, ids)
        };
        let mut decisions = Decisions::default();
        if let Ok(event) = Event::new(APPEARANCE, vec![json!({ "looks": looks })]) {
            decisions.order([member.id], &event);
        }
        self.dispatch(decisions);
        Ok(())
    }

    /// `romevi:street` to `player`'s game.
    fn answer_street(&self, player: PlayerId, answers: Vec<Answer>) {
        let (mut accepted, mut refused) = (Vec::new(), Vec::new());
        for answer in answers {
            match answer {
                Answer::Accepted(reference, id) => accepted.push(json!([reference, id.get()])),
                Answer::Refused(reference, code) => refused.push(json!([reference, code as u32])),
            }
        }
        let mut decisions = Decisions::default();
        if let Ok(event) = Event::new(
            ANSWER,
            vec![json!({"accepted": accepted, "refused": refused})],
        ) {
            decisions.order([player], &event);
        }
        self.dispatch(decisions);
    }
}
#[cfg(test)]
mod tests;

#[cfg(test)]
mod load;
