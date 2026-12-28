// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What games ask of shared vehicles (`vehicle.propose`, `vehicle.seat`, `vehicle.leave`) and
//! pickups (`pickup.take`): checked, put to the resources by the server, checked again and
//! settled.
use std::time::Instant;

use romevi_session::entity::{EntityId, Kind};
use romevi_session::order::{Order, Proposal, Seat};
use romevi_session::resource::Event;
use romevi_session::{DRIVER, Error};
use serde_json::json;

use crate::world::decisions::Decisions;
use crate::world::entities::known_models::ModelRules;
use crate::world::entities::{self, Happening, Origin, Refusal};
use crate::world::roster::Requester;
use crate::world::rules::told;
use crate::world::vehicles::{
    CREATED, ENTERING, Pending, VEHICLE_PROPOSED, entered, event, model_value,
};
use crate::world::{Moment, World};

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
    pub(crate) fn refused(&self, code: Refusal, decisions: &mut Decisions) {
        let answer = match self {
            Self::Propose { reference, .. } => Order::Proposal(Proposal {
                reference: *reference,
                entity: 0,
                code: code as u32,
            }),
            Self::Seat { entity, seat, .. } => Order::Seat(Seat {
                entity: entity.get(),
                seat: *seat,
                granted: false,
                code: code as u32,
            }),
            Self::Pickup { entity, .. } => crate::world::objects::answer(*entity, Some(code)),
        };
        decisions.order([self.player()], &answer);
    }
}

impl<L> World<L> {
    /// Whether `pending` may go ahead as things stand.
    fn check(&self, pending: &Pending, requires_spawn: bool) -> Result<(), Refusal> {
        let at = self.member_at(pending.player(), pending.connection(), requires_spawn)?;
        match pending {
            Pending::Propose {
                player,
                model,
                body,
                seat,
                ..
            } => {
                if *seat != DRIVER || self.entities.seat_of(*player).is_some() {
                    return Err(Refusal::Seat);
                }
                // A routing bucket in lockdown takes no vehicle a game brings in.
                let bucket = self.entities.routing.bucket_of(*player);
                if !self.entities.routing.lockdown(bucket).vehicles() {
                    return Err(Refusal::Resource);
                }
                if self.proposal_refused(*model) {
                    return Err(Refusal::Resource);
                }
                if *model == 0 || !body.valid() {
                    return Err(Refusal::State);
                }
                let at = at.ok_or(Refusal::Absent)?;
                if entities::distance(at, body.position) > entities::SEAT_REACH {
                    return Err(Refusal::TooFar);
                }
                if self.entities.len() >= entities::MAX_ENTITIES
                    || self.entities.brought_by(*player) >= entities::MAX_PROPOSED
                {
                    return Err(Refusal::Limit);
                }
                Ok(())
            }
            // A fastened player's game takes no seat: a resource lets them go first.
            Pending::Seat { player, .. } if self.fastened_to(*player).is_some() => {
                Err(Refusal::Attached)
            }
            Pending::Seat { player, entity, .. } if self.turned_away(*player, *entity) => {
                Err(Refusal::Locked)
            }
            Pending::Seat {
                player,
                entity,
                seat,
                ..
            } => self.entities.may_sit(*player, *entity, *seat, at),
            Pending::Pickup { player, entity, .. } => self.may_take(*player, *entity, at),
        }
    }

    /// Check a decision a game asked for: refused at once, or handed back for the resources to
    /// be asked (`crate::app::questions`) before it is settled.
    pub(crate) fn ask(&self, pending: Pending, moment: Moment) -> (Option<Pending>, Decisions) {
        let mut decisions = Decisions::default();
        match self.check(&pending, moment.requires_spawn) {
            Err(code) => {
                pending.refused(code, &mut decisions);
                (None, decisions)
            }
            Ok(()) => (Some(pending), decisions),
        }
    }

    /// `pickup.take` from `member`'s game, asked as [`World::ask`] asks.
    pub(crate) fn take_pickup(
        &self,
        member: &Requester,
        entity: u32,
        moment: Moment,
    ) -> Result<(Option<Pending>, Decisions), Error> {
        let id = EntityId::new(u64::from(entity)).ok_or(Error::BadFrame)?;
        let model = self.entities.get(id).map_or(0, |entity| entity.model);
        let pending = Pending::Pickup {
            player: member.id,
            connection: member.connection,
            entity: id,
            model,
        };
        Ok(self.ask(pending, moment))
    }

    /// The resources answered (`refused` if one cancelled): check again, and decide.
    /// The model of a vehicle a game brings in is one the server knows, or as the owner's
    /// `models` say.
    pub(crate) fn settle(
        &mut self,
        pending: Pending,
        refused: bool,
        moment: Moment,
        models: ModelRules,
    ) -> Decisions {
        let mut decisions = Decisions::default();
        let checked = if refused {
            Err(Refusal::Resource)
        } else {
            self.check(&pending, moment.requires_spawn)
        };
        let checked = checked.and_then(|()| match pending {
            Pending::Propose { player, model, .. } => {
                self.model_known(&mut decisions, (player, model), models, moment.now)
            }
            _ => Ok(()),
        });
        match checked {
            Err(code) => pending.refused(code, &mut decisions),
            Ok(()) => self.settled(&pending, moment.now, &mut decisions),
        }
        decisions
    }

    /// A decision that holds, made.
    fn settled(&mut self, pending: &Pending, now: Instant, decisions: &mut Decisions) {
        match pending {
            Pending::Pickup { player, entity, .. } => self.taken(*player, *entity, now, decisions),
            Pending::Propose { .. } => self.brought(pending, now, decisions),
            Pending::Seat {
                player,
                entity,
                seat,
                ..
            } => {
                let at = self.pose(*player).map(|pose| pose.position());
                match self.entities.sit(*player, *entity, *seat, at, false, now) {
                    Err(code) => pending.refused(code, decisions),
                    Ok(sat) => {
                        let answer = Order::Seat(Seat {
                            entity: entity.get(),
                            seat: *seat,
                            granted: true,
                            code: 0,
                        });
                        decisions.order([*player], &answer);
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

    /// A vehicle a game proposed, brought into the world with its player at the wheel.
    fn brought(&mut self, pending: &Pending, now: Instant, decisions: &mut Decisions) {
        let Pending::Propose {
            player,
            reference,
            model,
            body,
            ..
        } = pending
        else {
            return;
        };
        let created = self
            .entities
            .create(Kind::Vehicle, *model, body, Origin::Player(*player));
        let id = match created {
            Ok(id) => id,
            Err(code) => return pending.refused(code, decisions),
        };
        let sat = match self.entities.sit(*player, id, DRIVER, None, true, now) {
            Ok(sat) => sat,
            Err(code) => {
                self.entities.remove(id);
                return pending.refused(code, decisions);
            }
        };
        info!(
            "vehicle",
            "{} brought a vehicle into the world · #{} · entity {id}",
            self.name(*player),
            player.get()
        );
        let answer = Order::Proposal(Proposal {
            reference: *reference,
            entity: id.get(),
            code: 0,
        });
        decisions.order([*player], &answer);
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

    /// `vehicle.leave` from `member`'s game: its player is out of `entity`.
    pub(crate) fn left_vehicle(
        &mut self,
        member: &Requester,
        entity: u32,
    ) -> Result<Decisions, Error> {
        let mut decisions = Decisions::default();
        let held = self
            .seats
            .get(&member.id)
            .is_some_and(|seat| seat.connection == member.connection);
        if !held {
            return Err(Error::Key);
        }
        if self
            .entities
            .seat_of(member.id)
            .is_some_and(|(id, _)| id.get() == entity)
            && let Some((id, seat)) = self.entities.leave(member.id)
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
        Ok(decisions)
    }
}
