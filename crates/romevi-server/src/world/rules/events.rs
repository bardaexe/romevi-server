// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own street events (`crate::world::events` holds the rules): what a game says of the
//! one it hosts, who may host the next, and what ends one.
use std::collections::BTreeSet;

use romevi_session::entity::{self, EntityId};
use romevi_session::order::{EventAnswer, EventEnd, EventEntities, Order};
use romevi_session::packet::{Ambient, MAX_EVENT_PROPOSALS};
use romevi_session::resource::Event;
use romevi_session::{Error, PlayerId};
use serde_json::{Value, json};

use crate::world::decisions::Decisions;
use crate::world::entities::{self, known_models::ModelRules};
use crate::world::events::{
    Asker, EndReason, How, Kind, Kinds, LOOK_EVERY, Program, Refusal, Rules, Shared, Start,
    attackers, beside, claim, release, seat, settle,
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
    /// The rules of the models games bring in.
    pub(crate) models: ModelRules,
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

    /// `member`'s game started an event: its place taken until the resources were asked
    /// ([`event_settled`](Self::event_settled)), or refused and answered.
    pub(crate) fn event_started(
        &mut self,
        member: &Requester,
        start: Start,
        settings: &EventSettings,
        moment: Moment,
    ) -> (Option<EventAsked>, Decisions) {
        let asker = self
            .member_at(member.id, member.connection, moment.requires_spawn)
            .ok()
            .and_then(|_| self.event_asker(member.id, settings, moment));
        let checked = match asker {
            None => Err(Refusal::NotHost),
            Some(asker) => {
                let rules = (&settings.rules, &self.event_zones);
                self.world_events
                    .check(&asker, start, rules, moment.now)
                    .map(|program| (asker, program))
            }
        };
        match checked {
            Ok((asker, program)) => {
                let id = self.world_events.accept(&asker, start, program, moment.now);
                let asked = EventAsked {
                    id,
                    player: member.id,
                };
                (Some(asked), Decisions::default())
            }
            Err(why) => {
                self.world_events.refuse(why);
                let mut decisions = Decisions::default();
                answer(&mut decisions, member.id, start.reference, Err(why));
                (None, decisions)
            }
        }
    }

    /// The resources were asked about event `id` (`allowed`: none refused it): it runs, or its
    /// script is told to leave.
    pub(crate) fn event_settled(
        &mut self,
        id: u32,
        allowed: bool,
        settings: &EventSettings,
        moment: Moment,
    ) -> Decisions {
        let mut decisions = Decisions::default();
        if !allowed {
            if self.end_event(id, EndReason::Refused, moment, &mut decisions) {
                self.world_events.refuse(Refusal::Resource);
            }
            return decisions;
        }
        if !self.world_events.allowed(id) {
            return decisions;
        }
        if let Some(running) = self.world_events.get(id) {
            info!(
                "world",
                "street event {id} ({}) runs in {}'s game",
                running.program.name,
                self.name(running.host)
            );
            answer(&mut decisions, running.host, running.reference, Ok(id));
            tell(
                &mut decisions,
                STARTED,
                vec![described(id, running.program)],
            );
        }
        decisions.extend(self.tell_events(settings, moment));
        decisions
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
        if !running.accepted {
            // Its host has no id for it yet: it hears it is refused.
            let refused = Err(Refusal::Resource);
            answer(decisions, running.host, running.reference, refused);
        } else if reason != EndReason::Finished {
            let end = EventEnd {
                event: id,
                reason: reason.name().into(),
            };
            decisions.order([running.host], &Order::EventEnd(end));
        }
        let ended = vec![described(id, running.program), json!(reason.name())];
        tell(decisions, ENDED, ended);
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
        let unknown = self.unknown_of_event(
            &mut decisions,
            (member.id, event),
            proposals,
            (settings.models, moment),
        );
        let (unknown, proposals): (Vec<Ambient>, Vec<Ambient>) = proposals
            .iter()
            .cloned()
            .partition(|proposal| unknown.contains(&proposal.reference));
        let refuse = |why: entities::Refusal| Shared {
            accepted: Vec::new(),
            refused: refused(&proposals, why),
        };
        let at = self
            .member_at(member.id, member.connection, moment.requires_spawn)
            .ok()
            .flatten();
        let hosted = self
            .world_events
            .hosted_by(member.id)
            .filter(|(id, _)| *id == event);
        let mut shared = match (hosted, at) {
            (Some(running), Some(at)) => {
                let kept_free = |proposal: &Ambient| self.event_zones.hold(proposal.position);
                if proposals.iter().any(kept_free) {
                    self.end_event(event, EndReason::Zone, moment, &mut decisions);
                    refuse(entities::Refusal::NotYours)
                } else {
                    let bounds = (usize::from(settings.rules.entities), moment.now);
                    let shared = settle(&mut self.entities, running, at, &proposals, bounds);
                    for claimed in claims.iter().filter_map(|id| EntityId::new(u64::from(*id))) {
                        claim(&mut self.entities, running, at, claimed);
                    }
                    shared
                }
            }
            (None, _) => refuse(entities::Refusal::NotYours),
            (_, None) => refuse(entities::Refusal::Absent),
        };
        let models = refused(&unknown, entities::Refusal::Model);
        shared.refused.extend(models);
        if !shared.accepted.is_empty() || !shared.refused.is_empty() {
            let answer = EventEntities {
                event,
                accepted: shared.accepted,
                refused: shared.refused,
            };
            decisions.order([member.id], &Order::EventEntities(answer));
        }
        Ok(decisions)
    }

    /// The people and vehicles among `proposals`, by reference, whose model the server does not know
    /// and the owner's rules refuse, when `player` hosts `event`. A script's things are not asked
    /// about: the streets, which make a model known, have none.
    fn unknown_of_event(
        &mut self,
        decisions: &mut Decisions,
        (player, event): (PlayerId, u32),
        proposals: &[Ambient],
        (models, moment): (ModelRules, Moment),
    ) -> BTreeSet<u32> {
        let hosted = self.world_events.hosted_by(player);
        if hosted.is_none_or(|(id, _)| id != event) {
            return BTreeSet::new();
        }
        let mut unknown = BTreeSet::new();
        for proposal in proposals {
            if proposal.kind != entity::Kind::Object.code()
                && self
                    .model_known(decisions, (player, proposal.model), models, moment.now)
                    .is_err()
            {
                unknown.insert(proposal.reference);
            }
        }
        unknown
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
        if self.world_events.at_rest(&settings.rules) {
            return Decisions::default();
        }
        let askers = self.event_askers(&settings, moment);
        let rules = (&settings.rules, &self.event_zones);
        let over = self
            .world_events
            .overdue(&askers, rules, &self.entities, moment.now);
        let mut decisions = Decisions::default();
        for (id, reason) in over {
            self.end_event(id, reason, moment, &mut decisions);
        }
        self.take_parts(&askers, moment, &mut decisions);
        decisions.extend(self.tell_events(&settings, moment));
        decisions
    }

    /// Who came to take part in an event since the last round: near or in what is its own, or by
    /// hurting its people.
    fn take_parts(&mut self, askers: &[Asker], moment: Moment, decisions: &mut Decisions) {
        let mut parts: Vec<(u32, PlayerId, How)> = Vec::new();
        for asker in askers {
            let beside = beside(&self.entities, asker);
            parts.extend(
                beside
                    .into_iter()
                    .map(|(event, how)| (event, asker.id, how)),
            );
        }
        let since = moment.now.checked_sub(LOOK_EVERY * 2).unwrap_or(moment.now);
        for (event, _) in self.world_events.running() {
            let hitters = attackers(&self.entities, event, since);
            parts.extend(hitters.into_iter().map(|player| (event, player, How::Hit)));
        }
        for (event, player, how) in parts {
            self.takes_part(event, player, how, decisions);
        }
    }

    /// `player` takes part in event `event`, by `how`: told to the resources the first time.
    fn takes_part(&mut self, event: u32, player: PlayerId, how: How, decisions: &mut Decisions) {
        if !self.world_events.take_part(event, player, how) {
            return;
        }
        if let Some(running) = self.world_events.get(event) {
            let args = vec![
                described(event, running.program),
                json!(player.get()),
                json!(how.name()),
            ];
            tell(decisions, TOOK_PART, args);
        }
    }

    /// Player `victim` was hurt by `attacker` (a player's or an entity's id): by one of an
    /// event's own, they take part in it.
    pub(crate) fn hurt_in_event(
        &mut self,
        victim: PlayerId,
        attacker: Option<u64>,
        decisions: &mut Decisions,
    ) {
        let event = attacker
            .and_then(EntityId::new)
            .and_then(|entity| self.entities.get(entity)?.event());
        if let Some(event) = event {
            self.takes_part(event, victim, How::Hit, decisions);
        }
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

/// Told to the resources: an event began to run `[event]`, a player takes part
/// `[event, player, how]`, an event is over `[event, reason]`; the event as `{id, name, kind}`.
pub(crate) const STARTED: &str = "romevi:worldEventStarted";
pub(crate) const TOOK_PART: &str = "romevi:worldEventTookPart";
pub(crate) const ENDED: &str = "romevi:worldEventEnded";

/// An event the resources are asked about (`WorldEvent.OnStarting`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EventAsked {
    pub(crate) id: u32,
    /// Its host.
    pub(crate) player: PlayerId,
}

/// The answer to the event `host`'s game numbered `reference`: its id, or why not.
fn answer(
    decisions: &mut Decisions,
    host: PlayerId,
    reference: u32,
    outcome: Result<u32, Refusal>,
) {
    let answer = EventAnswer {
        reference,
        event: outcome.ok(),
        code: outcome.err().map_or(0, |why| why as u32),
    };
    decisions.order([host], &Order::EventAnswer(answer));
}

/// Every one of `proposals` refused, by its reference.
fn refused(proposals: &[Ambient], why: entities::Refusal) -> Vec<(u32, u32)> {
    let of = |proposal: &Ambient| (proposal.reference, why as u32);
    proposals.iter().map(of).collect()
}

fn tell(decisions: &mut Decisions, name: &str, args: Vec<Value>) {
    if let Ok(event) = Event::new(name, args) {
        decisions.resources.push((0, event));
    }
}

/// Event `id` as resources hear of it.
fn described(id: u32, program: &Program) -> Value {
    json!({ "id": id, "name": program.name, "kind": program.kind.name() })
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
