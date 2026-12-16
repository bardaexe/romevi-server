// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game's blast claims (`blast.explosion`, `blast.projectile`, `blast.fire`, `blast.burning`,
//! `game.hooks`), judged and decided.
use std::time::Instant;

use romevi_session::blast::{Burning, Explosion, Ignition, Launch, Refusal};
use romevi_session::packet::ToServer;
use romevi_session::{Error, PlayerId};
use serde_json::json;

use super::{Boom, vehicle_claim};
use crate::app::{Hub, Requester};
use crate::world::blasts::orders::{PROJECTILE, event, refuse};
use crate::world::blasts::{MAX_CLAIM_SCALE, PROJECTILE_RANGE, path_distance};
use crate::world::decisions::Decisions;

impl Hub {
    /// A packet of a game's that is a blast claim: judged, and what it decided sent. `None` for
    /// any other packet.
    pub(crate) fn blast_claim(
        &self,
        member: &Requester,
        packet: &ToServer,
    ) -> Option<Result<(), Error>> {
        Some(match packet {
            ToServer::Explosion(claim) => self.explosion_claim(member, claim),
            ToServer::Projectile(claim) => self.launch_claim(member, claim),
            ToServer::Fire(claim) => self.fire_claim(member, claim),
            ToServer::Burning { burning } => self.burning_claim(member, *burning),
            ToServer::Hooks { on } => self.hooks_said(member, *on),
            _ => return None,
        })
    }

    fn explosion_claim(&self, member: &Requester, claim: &Explosion) -> Result<(), Error> {
        let moment = self.blast_moment();
        let mut decisions = Decisions::default();
        let mut wrecked = None;
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let mut book = self.blasts.lock().unwrap_or_else(|e| e.into_inner());
            self.blast_claimer(&lobby, &mut book, member, moment.now)?;
            let position = self.blast_place(&lobby, member.id);
            let judged = book
                .judge_explosion(claim, member.id, position, moment.now)
                .and_then(|flight| {
                    let vehicle = match claim.vehicle {
                        Some(vehicle) => Some(vehicle_claim(&lobby, member.id, vehicle)?),
                        None => None,
                    };
                    Ok((flight, vehicle))
                });
            match judged {
                Err(refusal) => refuse(&mut decisions, member.id, "explosion", refusal, 0),
                Ok((flight, vehicle)) => {
                    // The vehicle is a wreck, as the claimer's game has it.
                    if let Some(id) = vehicle
                        && lobby.entities.wreck_reported(id) == Ok(true)
                    {
                        wrecked = Some(id);
                    }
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
                        bucket: Self::blast_bucket(&lobby, Some(member.id)),
                    };
                    self.explode(
                        &mut lobby,
                        &mut book,
                        &mut decisions,
                        &boom,
                        Some(member.id),
                        moment,
                    );
                }
            }
        }
        if let Some(id) = wrecked {
            crate::app::ops::happenings::told(
                vec![crate::world::entities::Happening::Destroyed { entity: id }],
                &mut decisions,
            );
        }
        self.dispatch(decisions);
        Ok(())
    }

    fn launch_claim(&self, member: &Requester, claim: &Launch) -> Result<(), Error> {
        let moment = self.blast_moment();
        let mut decisions = Decisions::default();
        {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let mut book = self.blasts.lock().unwrap_or_else(|e| e.into_inner());
            self.blast_claimer(&lobby, &mut book, member, moment.now)?;
            let position = self.blast_alive(&lobby, member.id);
            match book.judge_launch(claim, member.id, position, moment.now) {
                Err(refusal) => refuse(
                    &mut decisions,
                    member.id,
                    "projectile",
                    refusal,
                    u64::from(claim.id),
                ),
                Ok(id) => {
                    let bucket = Self::blast_bucket(&lobby, Some(member.id));
                    let audience = self.blast_audience(&lobby, bucket, Some(member.id), |place| {
                        path_distance(place, claim.at, claim.velocity) <= PROJECTILE_RANGE
                    });
                    if let Some(order) = event(
                        PROJECTILE,
                        json!({
                            "id": id,
                            "owner": member.id.get(),
                            "weapon": claim.weapon,
                            "at": claim.at,
                            "velocity": claim.velocity,
                        }),
                    ) {
                        decisions.order(audience, &order);
                    }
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
        }
        self.dispatch(decisions);
        Ok(())
    }

    fn fire_claim(&self, member: &Requester, claim: &Ignition) -> Result<(), Error> {
        let moment = self.blast_moment();
        let mut decisions = Decisions::default();
        {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let mut book = self.blasts.lock().unwrap_or_else(|e| e.into_inner());
            self.blast_claimer(&lobby, &mut book, member, moment.now)?;
            let position = self.blast_place(&lobby, member.id);
            let target = claim
                .player
                .map(PlayerId::new)
                .filter(|_| claim.on == Burning::Player);
            // A player of another routing bucket is not there to set alight.
            let bucket = Self::blast_bucket(&lobby, Some(member.id));
            let target_place = target
                .filter(|t| Self::blast_bucket(&lobby, Some(*t)) == bucket)
                .and_then(|t| self.blast_alive(&lobby, t));
            let judged = book
                .judge_fire(claim, position, target_place)
                .and_then(|()| match (claim.on, claim.vehicle) {
                    (Burning::Vehicle, Some(vehicle)) => {
                        vehicle_claim(&lobby, member.id, vehicle).map(|_| ())
                    }
                    (Burning::Vehicle, None) => Err(Refusal::Vehicle),
                    _ => Ok(()),
                });
            match judged {
                Err(refusal) => refuse(&mut decisions, member.id, "fire", refusal, 0),
                Ok(()) => {
                    let owner = claim.own.then_some(member.id);
                    match target {
                        Some(target) => {
                            book.ignite(target, owner, claim.weapon, moment.now);
                        }
                        None => book.add_fire_in(claim.at, bucket, owner, claim.weapon, moment.now),
                    }
                    self.fire_orders(
                        &lobby,
                        &mut decisions,
                        (claim.at, bucket),
                        owner,
                        target,
                        claim.vehicle.filter(|_| claim.on == Burning::Vehicle),
                        claim.weapon,
                        (Some(member.id), member.id.get()),
                    );
                }
            }
        }
        self.dispatch(decisions);
        Ok(())
    }

    /// `player`'s game says its player started or stopped burning (`blast.burning`). A start
    /// is judged as a fire on them; one the server had no burn for is shown in the games near
    /// them and told to resources, as a fire they caught.
    fn burning_claim(&self, member: &Requester, burning: bool) -> Result<(), Error> {
        let moment = self.blast_moment();
        let mut decisions = Decisions::default();
        {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let mut book = self.blasts.lock().unwrap_or_else(|e| e.into_inner());
            self.blast_claimer(&lobby, &mut book, member, moment.now)?;
            if !burning {
                book.report_burning(member.id, false, moment.now);
            } else {
                let judged = match self.blast_alive(&lobby, member.id) {
                    None => Err(Refusal::Claimer),
                    Some(_) if !book.rules.fire_allowed => Err(Refusal::Forbidden),
                    Some(place) if book.rules.forbidden_at(place) => Err(Refusal::Zone),
                    Some(place) => Ok(place),
                };
                match judged {
                    Err(refusal) => refuse(&mut decisions, member.id, "fire", refusal, 0),
                    Ok(place) => {
                        if book.report_burning(member.id, true, moment.now) {
                            self.fire_orders(
                                &lobby,
                                &mut decisions,
                                (place, Self::blast_bucket(&lobby, Some(member.id))),
                                None,
                                Some(member.id),
                                None,
                                0,
                                (Some(member.id), member.id.get()),
                            );
                        }
                    }
                }
            }
        }
        self.dispatch(decisions);
        Ok(())
    }

    /// `player`'s game says whether its hooks are on (`game.hooks`).
    fn hooks_said(&self, member: &Requester, on: bool) -> Result<(), Error> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let mut book = self.blasts.lock().unwrap_or_else(|e| e.into_inner());
        self.blast_claimer(&lobby, &mut book, member, Instant::now())?;
        book.set_hooks(member.id, on);
        Ok(())
    }
}
