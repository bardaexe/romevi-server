// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What games ask of shared vehicles (`vehicle.propose`, `vehicle.seat`, `vehicle.leave`):
//! checked, put to the resources, checked again and settled.
use std::time::Instant;

use romevi_session::entity::{Body, EntityId, Kind};
use romevi_session::resource::Event;
use romevi_session::{DRIVER, Error};
use serde_json::json;

use crate::app::ops::happenings::told;
use crate::app::{Hub, Lobby, Requester};
use crate::world::decisions::Decisions;
use crate::world::entities::{self, Happening, Origin, Refusal};
use crate::world::vehicles::{
    CREATED, ENTERING, PROPOSAL, Pending, SEAT, VEHICLE_PROPOSED, entered, event, model_value,
};

impl Pending {
    /// What the resources are asked: a hook that asks may refuse it (`EntityHooks::asked`).
    pub(crate) fn event(&self) -> Event {
        let (name, body) = match self {
            Self::Propose { model, body, .. } => (
                VEHICLE_PROPOSED,
                json!({
                    "model": model_value(*model),
                    "position": body.position,
                    "heading": body.heading(),
                }),
            ),
            Self::Seat { entity, seat, .. } => {
                (ENTERING, json!({"vehicle": entity.get(), "seat": seat}))
            }
            Self::Pickup { entity, model, .. } => (
                crate::world::objects::PICKING_UP,
                json!({"pickup": entity.get(), "model": model_value(*model)}),
            ),
        };
        Event::new(name, vec![body]).unwrap_or_else(|_| Event {
            name: name.to_owned(),
            args: Vec::new(),
        })
    }

    /// The answer when it is refused.
    fn refused(&self, code: Refusal, decisions: &mut Decisions) {
        let answer = match self {
            Self::Propose { reference, .. } => event(
                PROPOSAL,
                json!({"reference": reference, "entity": 0, "code": code as u32}),
            ),
            Self::Seat { entity, seat, .. } => event(
                SEAT,
                json!({"entity": entity.get(), "seat": seat, "granted": false, "code": code as u32}),
            ),
            Self::Pickup { entity, .. } => crate::world::objects::answer(*entity, Some(code)),
        };
        if let Some(answer) = answer {
            decisions.order([self.player()], &answer);
        }
    }
}

impl Hub {
    /// Whether `pending` may go ahead as things stand.
    fn check(&self, lobby: &Lobby, pending: &Pending) -> Result<(), Refusal> {
        let at = self.member_at(lobby, pending.player(), pending.connection())?;
        match pending {
            Pending::Propose {
                player,
                model,
                body,
                seat,
                ..
            } => {
                if *seat != DRIVER || lobby.entities.seat_of(*player).is_some() {
                    return Err(Refusal::Seat);
                }
                // A routing bucket in lockdown takes no vehicle a game brings in.
                let bucket = lobby.entities.routing.bucket_of(*player);
                if !lobby.entities.routing.lockdown(bucket).vehicles() {
                    return Err(Refusal::Resource);
                }
                if *model == 0 || !body.valid() {
                    return Err(Refusal::State);
                }
                let at = at.ok_or(Refusal::Absent)?;
                if entities::distance(at, body.position) > entities::SEAT_REACH {
                    return Err(Refusal::TooFar);
                }
                if lobby.entities.len() >= entities::MAX_ENTITIES
                    || lobby.entities.brought_by(*player) >= entities::MAX_PROPOSED
                {
                    return Err(Refusal::Limit);
                }
                Ok(())
            }
            Pending::Seat {
                player,
                entity,
                seat,
                ..
            } => lobby.entities.may_sit(*player, *entity, *seat, at),
            Pending::Pickup { player, entity, .. } => {
                crate::app::ops::objects::may_take(lobby, *player, *entity, at)
            }
        }
    }

    /// `vehicle.propose` from `member`'s game.
    pub(crate) fn propose(
        &self,
        member: &Requester,
        reference: u32,
        model: u64,
        body: Body,
        seat: i8,
    ) -> Result<(), Error> {
        self.ask(Pending::Propose {
            player: member.id,
            connection: member.connection,
            reference,
            model,
            body,
            seat,
        });
        Ok(())
    }

    /// `vehicle.seat` from `member`'s game.
    pub(crate) fn ask_seat(&self, member: &Requester, entity: u32, seat: i8) -> Result<(), Error> {
        let Some(entity) = EntityId::new(u64::from(entity)) else {
            return Err(Error::BadFrame);
        };
        self.ask(Pending::Seat {
            player: member.id,
            connection: member.connection,
            entity,
            seat,
        });
        Ok(())
    }

    /// Check a decision, then put it to the resources (or settle it at once without them).
    pub(crate) fn ask(&self, pending: Pending) {
        let checked = {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            self.check(&lobby, &pending)
        };
        if let Err(code) = checked {
            let mut decisions = Decisions::default();
            pending.refused(code, &mut decisions);
            self.dispatch(decisions);
            return;
        }
        match self.resources.get() {
            Some(service) => {
                if let Err(pending) = service.decide(pending) {
                    warn!(
                        "vehicle",
                        "the resources' queue is full; a vehicle decision was refused"
                    );
                    let mut decisions = Decisions::default();
                    pending.refused(Refusal::Busy, &mut decisions);
                    self.dispatch(decisions);
                }
            }
            None => self.settle(pending, false),
        }
    }

    /// The resources answered (`refused` if one cancelled): check again, and decide.
    pub(crate) fn settle(&self, pending: Pending, refused: bool) {
        let mut decisions = Decisions::default();
        let now = Instant::now();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let checked = if refused {
                Err(Refusal::Resource)
            } else {
                self.check(&lobby, &pending)
            };
            match checked {
                Err(code) => pending.refused(code, &mut decisions),
                Ok(()) => self.apply(&mut lobby, &pending, now, &mut decisions),
            }
        }
        self.dispatch(decisions);
    }

    fn apply(&self, lobby: &mut Lobby, pending: &Pending, now: Instant, decisions: &mut Decisions) {
        match pending {
            Pending::Pickup { player, entity, .. } => {
                crate::app::ops::objects::taken(lobby, *player, *entity, now, decisions)
            }
            Pending::Propose {
                player,
                reference,
                model,
                body,
                ..
            } => {
                let created =
                    lobby
                        .entities
                        .create(Kind::Vehicle, *model, body, Origin::Player(*player));
                let id = match created {
                    Ok(id) => id,
                    Err(code) => return pending.refused(code, decisions),
                };
                let sat = match lobby.entities.sit(*player, id, DRIVER, None, true, now) {
                    Ok(sat) => sat,
                    Err(code) => {
                        lobby.entities.remove(id);
                        return pending.refused(code, decisions);
                    }
                };
                info!(
                    "vehicle",
                    "{} brought a vehicle into the world · #{} · entity {id}",
                    lobby.name(*player),
                    player.get()
                );
                if let Some(answer) = event(
                    PROPOSAL,
                    json!({"reference": reference, "entity": id.get(), "code": 0}),
                ) {
                    decisions.order([*player], &answer);
                }
                decisions.resources.extend(
                    event(
                        CREATED,
                        json!({
                            "entity": id.get(),
                            "kind": Kind::Vehicle.name(),
                            "model": model_value(*model),
                            "creator": player.get(),
                        }),
                    )
                    .map(|event| (player.get(), event)),
                );
                decisions
                    .resources
                    .extend(entered(*player, id, DRIVER, None));
                told(sat.happenings, decisions);
            }
            Pending::Seat {
                player,
                entity,
                seat,
                ..
            } => {
                let at = lobby.pose(*player).map(|pose| pose.position());
                match lobby.entities.sit(*player, *entity, *seat, at, false, now) {
                    Err(code) => pending.refused(code, decisions),
                    Ok(sat) => {
                        if let Some(answer) = event(
                            SEAT,
                            json!({"entity": entity.get(), "seat": seat, "granted": true, "code": 0}),
                        ) {
                            decisions.order([*player], &answer);
                        }
                        if let Some((before, _)) = sat.from.filter(|(id, _)| id != entity) {
                            let seat = sat.from.map_or(0, |(_, seat)| seat);
                            told(
                                vec![Happening::Left {
                                    player: *player,
                                    entity: before,
                                    seat,
                                }],
                                decisions,
                            );
                        }
                        if sat.from != Some((*entity, *seat)) {
                            decisions
                                .resources
                                .extend(entered(*player, *entity, *seat, sat.from));
                        }
                        told(sat.happenings, decisions);
                    }
                }
            }
        }
    }

    /// `vehicle.leave` from `member`'s game: its player is out of `entity`.
    pub(crate) fn left_vehicle(&self, member: &Requester, entity: u32) -> Result<(), Error> {
        let mut decisions = Decisions::default();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let held = lobby
                .seats
                .get(&member.id)
                .is_some_and(|seat| seat.connection == member.connection);
            if !held {
                return Err(Error::Key);
            }
            if lobby
                .entities
                .seat_of(member.id)
                .is_some_and(|(id, _)| id.get() == entity)
                && let Some((id, seat)) = lobby.entities.leave(member.id)
            {
                told(
                    vec![Happening::Left {
                        player: member.id,
                        entity: id,
                        seat,
                    }],
                    &mut decisions,
                );
            }
        }
        self.dispatch(decisions);
        Ok(())
    }
}
