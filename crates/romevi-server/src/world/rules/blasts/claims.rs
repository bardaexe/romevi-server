// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game's blast claims (`blast.explosion`, `blast.projectile`, `blast.fire`, `blast.burning`,
//! `game.hooks`), judged and decided.
use romevi_session::blast::{Burning, Explosion, Ignition, Launch, Refusal};
use romevi_session::order::{Claim, Order, Projectile};
use romevi_session::packet::ToServer;
use romevi_session::{Error, PlayerId};
use serde_json::json;

use super::causes::Sighted;
use super::{Boom, Timing};
use crate::world::World;
use crate::world::ammo::Trigger;
use crate::world::blasts::orders::{PROJECTILE, event, refuse};
use crate::world::blasts::{MAX_CLAIM_SCALE, PROJECTILE_RANGE, path_distance};
use crate::world::decisions::Decisions;
use crate::world::roster::{Requester, Sight};

impl<L: Sight> World<L> {
    /// A packet of a game's that is a blast claim: judged, and what it decided. `None` for any
    /// other packet.
    pub(crate) fn blast_claim(
        &mut self,
        member: &Requester,
        packet: &ToServer,
        timing: Timing,
    ) -> Option<Result<Decisions, Error>> {
        Some(match packet {
            ToServer::Explosion(claim) => self.explosion_claim(member, claim, timing),
            ToServer::Projectile(claim) => self.launch_claim(member, claim, timing),
            ToServer::Fire(claim) => self.fire_claim(member, claim, timing),
            ToServer::Burning { burning } => self.burning_claim(member, *burning, timing),
            ToServer::Hooks { on } => self
                .hooks_said(member, *on, timing)
                .map(|()| Decisions::default()),
            _ => return None,
        })
    }

    fn explosion_claim(
        &mut self,
        member: &Requester,
        claim: &Explosion,
        timing: Timing,
    ) -> Result<Decisions, Error> {
        let moment = timing.moment;
        let mut decisions = Decisions::default();
        self.blast_claimer(member, moment)?;
        let position = self.blast_place(member.id, moment.requires_spawn);
        let judged = self
            .blasts
            .judge_explosion(claim, member.id, position, moment.now)
            .and_then(|flight| {
                let vehicle = match claim.vehicle {
                    Some(vehicle) => Some(self.vehicle_claim(member.id, vehicle)?),
                    None => None,
                };
                Ok((flight, vehicle))
            })
            .and_then(|(flight, vehicle)| {
                let blast = Sighted {
                    what: "an explosion",
                    at: claim.at,
                    detonation: flight.is_some(),
                    vehicle: claim.vehicle,
                    target: None,
                };
                self.blast_grounds(&mut decisions, member.id, &blast, timing)?;
                Ok((flight, vehicle))
            });
        match judged {
            Err(refusal) => refuse(&mut decisions, member.id, Claim::Explosion, refusal, 0),
            Ok((flight, vehicle)) => {
                // The vehicle is a wreck, as the claimer's game has it.
                let wrecked = vehicle.filter(|id| self.entities.wreck_reported(*id) == Ok(true));
                let boom = Boom {
                    at: claim.at,
                    kind: claim.kind,
                    scale: claim.scale.min(MAX_CLAIM_SCALE),
                    attacker: claim.own.then_some(member.id),
                    weapon: match (claim.weapon, flight) {
                        (0, Some((_, flight))) => flight.weapon,
                        (weapon, _) => weapon,
                    },
                    projectile: flight.map_or(0, |(id, _)| id),
                    vehicle: claim.vehicle,
                    seen: claim.seen,
                    bucket: self.blast_bucket(Some(member.id)),
                };
                self.explode(&mut decisions, &boom, Some(member.id), timing);
                if let Some(id) = wrecked {
                    crate::world::rules::told(
                        vec![crate::world::entities::Happening::Destroyed { entity: id }],
                        &mut decisions,
                    );
                }
            }
        }
        Ok(decisions)
    }

    fn launch_claim(
        &mut self,
        member: &Requester,
        claim: &Launch,
        timing: Timing,
    ) -> Result<Decisions, Error> {
        let moment = timing.moment;
        let mut decisions = Decisions::default();
        self.blast_claimer(member, moment)?;
        let position = self.blast_alive(member.id, moment.requires_spawn);
        // The round is spent whatever becomes of the launch: the game fired it.
        let fired = (claim.weapon, Trigger::Launch);
        let loaded = self.spend_round(member.id, fired, true, moment.now);
        self.keep_pouch(member.id, moment.now, false, &mut decisions);
        let judged = self
            .blasts
            .judge_launch(claim, member.id, position, moment.now);
        match judged.and_then(|id| loaded.then_some(id).ok_or(Refusal::Rounds)) {
            Err(refusal) => refuse(
                &mut decisions,
                member.id,
                Claim::Projectile,
                refusal,
                u64::from(claim.id),
            ),
            Ok(id) => {
                let bucket = self.blast_bucket(Some(member.id));
                let audience =
                    self.blast_audience(bucket, Some(member.id), moment.requires_spawn, |place| {
                        path_distance(place, claim.at, claim.velocity) <= PROJECTILE_RANGE
                    });
                let order = Order::Projectile(Projectile {
                    id,
                    owner: member.id.get(),
                    weapon: claim.weapon,
                    at: claim.at,
                    velocity: claim.velocity,
                });
                decisions.order(audience, &order);
                if let Some(told) = event(
                    PROJECTILE,
                    json!({
                        "id": id,
                        "weapon": claim.weapon,
                        "x": claim.at[0], "y": claim.at[1], "z": claim.at[2],
                        "vx": claim.velocity[0], "vy": claim.velocity[1], "vz": claim.velocity[2],
                    }),
                ) {
                    decisions.resources.push((member.id.get(), told));
                }
            }
        }
        Ok(decisions)
    }

    fn fire_claim(
        &mut self,
        member: &Requester,
        claim: &Ignition,
        timing: Timing,
    ) -> Result<Decisions, Error> {
        let moment = timing.moment;
        let spawn = moment.requires_spawn;
        let mut decisions = Decisions::default();
        self.blast_claimer(member, moment)?;
        let position = self.blast_place(member.id, spawn);
        let target = claim
            .player
            .map(PlayerId::new)
            .filter(|_| claim.on == Burning::Player);
        // A player of another routing bucket is not there to set alight.
        let bucket = self.blast_bucket(Some(member.id));
        let target_place = target
            .filter(|t| self.blast_bucket(Some(*t)) == bucket)
            .and_then(|t| self.blast_alive(t, spawn));
        let judged = self
            .blasts
            .judge_fire(claim, position, target_place)
            .and_then(|()| match (claim.on, claim.vehicle) {
                (Burning::Vehicle, Some(vehicle)) => {
                    self.vehicle_claim(member.id, vehicle).map(|_| ())
                }
                (Burning::Vehicle, None) => Err(Refusal::Vehicle),
                _ => Ok(()),
            })
            .and_then(|()| {
                let blast = Sighted {
                    what: "a fire",
                    at: claim.at,
                    detonation: false,
                    vehicle: claim.vehicle.filter(|_| claim.on == Burning::Vehicle),
                    target,
                };
                self.blast_grounds(&mut decisions, member.id, &blast, timing)
            });
        match judged {
            Err(refusal) => refuse(&mut decisions, member.id, Claim::Fire, refusal, 0),
            Ok(()) => {
                let owner = claim.own.then_some(member.id);
                match target {
                    Some(target) => {
                        self.blasts.ignite(target, owner, claim.weapon, moment.now);
                    }
                    None => {
                        self.blasts
                            .add_fire_in(claim.at, bucket, owner, claim.weapon, moment.now)
                    }
                }
                self.fire_orders(
                    &mut decisions,
                    (claim.at, bucket),
                    owner,
                    target,
                    claim.vehicle.filter(|_| claim.on == Burning::Vehicle),
                    claim.weapon,
                    (Some(member.id), member.id.get()),
                    spawn,
                );
            }
        }
        Ok(decisions)
    }

    /// `player`'s game says its player started or stopped burning (`blast.burning`). A start
    /// is judged as a fire on them; one the server had no burn for is shown in the games near
    /// them and told to resources, as a fire they caught.
    fn burning_claim(
        &mut self,
        member: &Requester,
        burning: bool,
        timing: Timing,
    ) -> Result<Decisions, Error> {
        let moment = timing.moment;
        let mut decisions = Decisions::default();
        self.blast_claimer(member, moment)?;
        if !burning {
            self.blasts.report_burning(member.id, false, moment.now);
            return Ok(decisions);
        }
        let judged = match self.blast_alive(member.id, moment.requires_spawn) {
            None => Err(Refusal::Claimer),
            Some(_) if !self.blasts.rules.fire_allowed => Err(Refusal::Forbidden),
            Some(place) if self.blasts.rules.forbidden_at(place) => Err(Refusal::Zone),
            Some(place) => Ok(place),
        };
        match judged {
            Err(refusal) => refuse(&mut decisions, member.id, Claim::Fire, refusal, 0),
            Ok(place) => {
                if self.blasts.report_burning(member.id, true, moment.now) {
                    let bucket = self.blast_bucket(Some(member.id));
                    self.fire_orders(
                        &mut decisions,
                        (place, bucket),
                        None,
                        Some(member.id),
                        None,
                        0,
                        (Some(member.id), member.id.get()),
                        moment.requires_spawn,
                    );
                }
            }
        }
        Ok(decisions)
    }

    /// `player`'s game says whether its hooks are on (`game.hooks`).
    fn hooks_said(&mut self, member: &Requester, on: bool, timing: Timing) -> Result<(), Error> {
        self.blast_claimer(member, timing.moment)?;
        self.blasts.set_hooks(member.id, on);
        Ok(())
    }
}
