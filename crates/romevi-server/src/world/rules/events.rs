// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own street events (`crate::world::events` holds the rules): what a game says of the
//! one it hosts, who may host the next, and what ends one.
use romevi_session::entity::EntityId;
use romevi_session::order::{EventAnswer, EventEnd, EventEntities, Order};
use romevi_session::packet::{Ambient, MAX_EVENT_PROPOSALS};
use romevi_session::{Error, PlayerId};

use crate::world::decisions::Decisions;
use crate::world::entities;
use crate::world::events::{
    Asker, EndReason, Kind, Kinds, Refusal, Rules, Shared, Start, claim, release, seat, settle,
};
use crate::world::features::Features;
use crate::world::roster::Requester;
use crate::world::rules::told;
use crate::world::{Moment, World};

/// The owner's settings the events go by, as they are now.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EventSettings {
    pub(crate) rules: Rules,
    /// The owner's switches, the events' kinds among them.
    pub(crate) features: Features,
}

impl<L> World<L> {
    /// `member`'s game says whether it can host at all.
    pub(crate) fn event_support(&mut self, member: &Requester, supported: bool) {
        if !supported {
            info!(
                "world",
                "{}'s game does not know its build's street events: it hosts none",
                self.name(member.id)
            );
        }
        self.world_events.supports(member.id, supported);
    }

    /// `member`'s game started an event: taken or refused, and answered; the other games of
    /// the bucket hear that its place is taken.
    pub(crate) fn event_started(
        &mut self,
        member: &Requester,
        start: Start,
        settings: &EventSettings,
        moment: Moment,
    ) -> Result<Decisions, Error> {
        let asker = self
            .member_at(member.id, member.connection, moment.requires_spawn)
            .ok()
            .and_then(|_| self.event_asker(member.id, settings, moment));
        let checked = match &asker {
            None => Err(Refusal::NotHost),
            Some(asker) => {
                let rules = (&settings.rules, &self.event_zones);
                self.world_events.check(asker, start, rules, moment.now)
            }
        };
        let mut decisions = Decisions::default();
        let mut answer = EventAnswer {
            reference: start.reference,
            event: None,
            code: 0,
        };
        match (checked, asker) {
            (Ok(program), Some(asker)) => {
                let id = self.world_events.accept(&asker, start, program, moment.now);
                info!(
                    "world",
                    "street event {id} ({}) runs in {}'s game",
                    program.name,
                    self.name(member.id)
                );
                answer.event = Some(id);
            }
            (Err(why), _) => {
                self.world_events.refuse(why);
                answer.code = why as u32;
            }
            (Ok(_), None) => {}
        }
        decisions.order([member.id], &Order::EventAnswer(answer));
        decisions.extend(self.tell_events(settings, moment));
        Ok(decisions)
    }

    /// `member`'s game says its event numbered `reference` is over.
    pub(crate) fn event_ended(
        &mut self,
        member: &Requester,
        reference: u32,
        moment: Moment,
    ) -> Result<Decisions, Error> {
        let mut decisions = Decisions::default();
        if let Some(id) = self.world_events.of_reference(member.id, reference) {
            self.end_event(id, EndReason::Finished, moment, &mut decisions);
        }
        Ok(decisions)
    }

    /// End event `id` for `reason`; whether it ran. Its host's game is told, unless it said so
    /// itself.
    pub(crate) fn end_event(
        &mut self,
        id: u32,
        reason: EndReason,
        moment: Moment,
        decisions: &mut Decisions,
    ) -> bool {
        let Some(running) = self.world_events.end(id, moment.now) else {
            return false;
        };
        info!(
            "world",
            "street event {id} ({}) is over: {}",
            running.program.name,
            reason.name()
        );
        if reason != EndReason::Finished {
            let end = EventEnd {
                event: id,
                reason: reason.name().into(),
            };
            decisions.order([running.host], &Order::EventEnd(end));
        }
        told(release(&mut self.entities, id), decisions);
        true
    }

    /// `member`'s game shares what the script of its event `event` made (`proposals`) or took over
    /// (`claims`): settled and answered. In a zone kept free of events, the event ends instead.
    pub(crate) fn event_shared(
        &mut self,
        member: &Requester,
        (event, proposals, claims): (u32, &[Ambient], &[u32]),
        settings: &EventSettings,
        moment: Moment,
    ) -> Result<Decisions, Error> {
        if proposals.len() > MAX_EVENT_PROPOSALS || claims.len() > MAX_EVENT_PROPOSALS {
            return Err(Error::BadFrame);
        }
        let mut decisions = Decisions::default();
        let refuse = |why: entities::Refusal| Shared {
            accepted: Vec::new(),
            refused: proposals
                .iter()
                .map(|proposal| (proposal.reference, why as u32))
                .collect(),
        };
        let at = self
            .member_at(member.id, member.connection, moment.requires_spawn)
            .ok()
            .flatten();
        let hosted = self
            .world_events
            .hosted_by(member.id)
            .filter(|(id, _)| *id == event);
        let shared = match (hosted, at) {
            (Some(running), Some(at)) => {
                let kept_free = |proposal: &Ambient| self.event_zones.hold(proposal.position);
                if proposals.iter().any(kept_free) {
                    self.end_event(event, EndReason::Zone, moment, &mut decisions);
                    refuse(entities::Refusal::NotYours)
                } else {
                    let bounds = (usize::from(settings.rules.entities), moment.now);
                    let shared = settle(&mut self.entities, running, at, proposals, bounds);
                    for claimed in claims.iter().filter_map(|id| EntityId::new(u64::from(*id))) {
                        claim(&mut self.entities, running, at, claimed);
                    }
                    shared
                }
            }
            (None, _) => refuse(entities::Refusal::NotYours),
            (_, None) => refuse(entities::Refusal::Absent),
        };
        if !proposals.is_empty() {
            let answer = EventEntities {
                event,
                accepted: shared.accepted,
                refused: shared.refused,
            };
            decisions.order([member.id], &Order::EventEntities(answer));
        }
        Ok(decisions)
    }

    /// `member`'s game says which people of its event `event` got into or out of a vehicle.
    pub(crate) fn event_seated(
        &mut self,
        member: &Requester,
        event: u32,
        seats: &[(u32, u32, i8)],
        moment: Moment,
    ) -> Result<Decisions, Error> {
        if seats.len() > MAX_EVENT_PROPOSALS {
            return Err(Error::BadFrame);
        }
        let hosts = self
            .world_events
            .hosted_by(member.id)
            .is_some_and(|(id, _)| id == event);
        if hosts {
            seat(&mut self.entities, event, seats, moment.now);
        }
        Ok(Decisions::default())
    }

    /// Once a second, in some game's sync: the events that must end ended, and every game told
    /// what changed for it. `settings` is read only when it is time.
    pub(crate) fn event_round(
        &mut self,
        settings: impl FnOnce() -> EventSettings,
        moment: Moment,
    ) -> Decisions {
        if !self.world_events.due(moment.now) {
            return Decisions::default();
        }
        let settings = settings();
        let players = &self.players;
        self.world_events
            .forget_gone(|player| players.contains_key(&player));
        let askers = self.event_askers(&settings, moment);
        let rules = (&settings.rules, &self.event_zones);
        let over = self
            .world_events
            .overdue(&askers, rules, &self.entities, moment.now);
        let mut decisions = Decisions::default();
        for (id, reason) in over {
            self.end_event(id, reason, moment, &mut decisions);
        }
        decisions.extend(self.tell_events(&settings, moment));
        decisions
    }

    /// Tell each game that can host what changed for it.
    fn tell_events(&mut self, settings: &EventSettings, moment: Moment) -> Decisions {
        let askers = self.event_askers(settings, moment);
        let rules = (&settings.rules, &self.event_zones);
        let mut decisions = Decisions::default();
        for (player, word) in self.world_events.words(&askers, rules, moment.now) {
            decisions.orders.push((player, Order::WorldEvents(word)));
        }
        decisions
    }

    /// Everyone in the world, as the events' rules need them.
    fn event_askers(&self, settings: &EventSettings, moment: Moment) -> Vec<Asker> {
        self.players
            .keys()
            .filter_map(|id| self.event_asker(*id, settings, moment))
            .collect()
    }

    /// Player `id`, when they are in the world and no spectator.
    fn event_asker(&self, id: PlayerId, settings: &EventSettings, moment: Moment) -> Option<Asker> {
        if !self.in_world(id, moment.requires_spawn) || self.spectating(id) {
            return None;
        }
        let at = self.pose(id)?.position();
        let bucket = self.entities.routing.bucket_of(id);
        let heard = self.seats.get(&id).and_then(|seat| seat.heard);
        let cell = entities::cell_of(at);
        let routing = &self.entities.routing;
        let open = routing.populated(bucket) && routing.lockdown(bucket).streets();
        Some(Asker {
            id,
            bucket,
            at,
            open,
            populates: open && self.entities.streets.populator(bucket, cell) == Some(id),
            heard: heard.is_some_and(|heard| {
                moment.now.saturating_duration_since(heard) < entities::SILENT
            }),
            kinds: kinds(&settings.features.with(&self.system_overrides(id))),
        })
    }
}

/// The kinds of event `features` has on.
fn kinds(features: &Features) -> Kinds {
    let on = |kind: Kind| features.switch(kind.setting()).unwrap_or(false);
    Kinds {
        crimes: on(Kind::Crimes),
        encounters: on(Kind::Encounters),
        police: on(Kind::Police),
        robberies: on(Kind::Robberies),
        activities: features.activities,
    }
}
