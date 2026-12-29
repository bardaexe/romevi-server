// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's own packets of a game about its player, a shot, a shared ped or a vehicle: each
//! kind handed to its rule.
use crate::app::{Hub, Requester};
use crate::world::fights::Claim;
use crate::world::rules::vehicles::fuel::Reading;
use crate::world::vehicles::Pending;
use romevi_session::Error;
use romevi_session::entity::EntityId;
use romevi_session::packet::ToServer;

impl Hub {
    /// A game's word on its own player: where they sit, what they aim at.
    pub(super) fn player_packet(&self, member: &Requester, packet: ToServer) -> Result<(), Error> {
        match packet {
            ToServer::Sit { sit } => {
                let now = self.moment().now;
                self.decide(|world| world.sat(member, sit, now))
            }
            ToServer::Aim { target } => {
                let requires_spawn = self.requires_spawn();
                self.decide(|world| world.aim_claim(member, target, requires_spawn))
            }
            _ => Ok(()),
        }
    }

    /// A game's shot: judged, and what it did carried out.
    pub(super) fn shot_packet(&self, member: &Requester, packet: ToServer) -> Result<(), Error> {
        let ToServer::Shot {
            seen,
            weapon,
            origin,
            direction,
            hit,
            shooter,
            pull,
        } = packet
        else {
            return Ok(());
        };
        let claim = Claim {
            seen,
            weapon,
            origin,
            direction,
            hit,
            shooter,
            pull,
        };
        let (moment, window) = (self.moment(), self.rewind_window());
        let (sight, rules) = (self.sight_settings(), self.shot_rules());
        self.decide(|world| world.shot(member, claim, moment, (window, &sight, rules)))
    }

    /// A game's word on a shared ped it simulates: a task ended, a seat for a ped that rides;
    /// or on what it can do with shared peds.
    pub(super) fn ped_packet(&self, member: &Requester, packet: ToServer) -> Result<(), Error> {
        match packet {
            ToServer::TaskEnded { entity, number } => {
                self.decide(|world| world.task_ended(member, entity, number))
            }
            ToServer::RideSeat {
                entity,
                vehicle,
                seat,
            } => {
                let now = self.moment().now;
                self.decide(|world| world.ride_seat(member, (entity, vehicle, seat), now))
            }
            ToServer::PedSupport(support) => {
                self.decide(|world| world.ped_support(member, support))
            }
            _ => Ok(()),
        }
    }

    /// The parts of a car broken in the game that simulates it.
    fn broken_parts(&self, member: &Requester, packet: ToServer) -> Result<(), Error> {
        match packet {
            ToServer::Condition {
                entity,
                doors: doors_off,
                tyres: tyres_burst,
                windows: windows_gone,
                repairs,
            } => {
                let reading = romevi_session::condition::VehicleCondition {
                    doors_off,
                    tyres_burst,
                    windows_gone,
                    repairs,
                };
                self.decide(|world| world.read_condition(member, (entity, reading)))
            }
            _ => Ok(()),
        }
    }

    /// A shared entity's copy is gone from the game that simulates it.
    pub(super) fn lost_packet(&self, member: &Requester, entity: u32) -> Result<(), Error> {
        let now = self.moment().now;
        let check = self.sync_rules().entities.place;
        self.decide(|world| world.lost_entity(member, entity, now, check))
    }

    /// A game's packet about a vehicle: a proposal or a seat request, put to the resources, then
    /// settled; or what it says of a car (its radio, plate, parts, broken parts or dirt).
    pub(super) fn vehicle_packet(&self, member: &Requester, packet: ToServer) -> Result<(), Error> {
        match packet {
            ToServer::Propose {
                reference,
                model,
                position,
                rotation,
                velocity,
                engine,
                body,
                flags,
                seat,
            } => {
                self.ask(Pending::Propose {
                    player: member.id,
                    connection: member.connection,
                    reference,
                    model,
                    body: romevi_session::entity::Body {
                        position,
                        rotation,
                        velocity,
                        engine,
                        body,
                        flags,
                        doors: 0,
                        inputs: Default::default(),
                    },
                    seat,
                });
                Ok(())
            }
            ToServer::Seat { entity, seat } => {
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
            ToServer::Radio { entity, station } => {
                self.decide(|world| world.tuned_radio(member, (entity, station)))
            }
            ToServer::Plate { entity, plate } => {
                self.decide(|world| world.read_plate(member, (entity, &plate)))
            }
            ToServer::Fitted(reading) => self.decide(|world| world.read_parts(member, reading)),
            ToServer::FittedSupport => self.decide(|world| world.parts_support(member)),
            broken @ ToServer::Condition { .. } => self.broken_parts(member, broken),
            ToServer::Fuel {
                entity,
                level,
                litres,
            } => {
                let reading = Reading {
                    entity,
                    level,
                    litres,
                };
                self.fuel_read(member, reading);
                Ok(())
            }
            ToServer::FilledUp { entity, level } => {
                self.filled_up(member, (entity, level));
                Ok(())
            }
            ToServer::Repaired { entity } => {
                self.repaired(member, entity);
                Ok(())
            }
            ToServer::Dirt { entity, dirt } => {
                let now = self.moment().now;
                self.decide(|world| world.read_dirt(member, (entity, dirt), now))
            }
            ToServer::Alarm { entity, on } => {
                let now = self.moment().now;
                self.decide(|world| world.said_alarm(member, (entity, on), now))
            }
            _ => Ok(()),
        }
    }
}
