// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The blast referee's side of the server (`super` holds the rules and the book): claims are
//! judged here, what was decided is ordered to the games in range over their push streams, and
//! resources are told.
//!
//! Orders to games, as events on the push stream:
//!
//! - `romevi:explosion` `{kind, at, scale, owner, weapon, projectile}`: show this explosion.
//!   `owner` is the player blamed (0: nobody); `projectile` the server's id of the launch it ends
//!   (0: none), whose copy goes. Sent to every game within [`EXPLOSION_RANGE`] but the
//!   claimer's, which showed it already.
//! - `romevi:projectile` `{id, owner, weapon, at, velocity}`: fly a copy of this launch. Sent to
//!   the games near its path but the thrower's.
//! - `romevi:fire` `{at, owner, player, vehicle, weapon}`: start this fire: on the player
//!   `player`, on the shared vehicle `vehicle`, or else in the world at `at` (0: none). Sent to
//!   the games within [`FIRE_RANGE`] but the claimer's.
//! - `romevi:blastRefused` `{claim, code, id}`: to the claimer, a claim the server did not take
//!   (`claim`: `explosion`, `projectile` or `fire`, a burn its game reported included; `code`:
//!   [`Refusal`]; `id`: the launch's number, for a projectile).
//! - The damage is phase 1's `romevi:damage` (`crate::world::fights`), with `cause` `explosion` or
//!   `fire`.
//!
//! Events for resources, with the claimer as `source` (0 for the server's own):
//! `romevi:explosion`, `romevi:projectile`, `romevi:fire`; the damage is `romevi:playerDamaged`
//! with `cause`, and deaths `romevi:playerDied`. A shared vehicle's explosion also raises
//! `romevi:vehicleDestroyed` (`crate::driving`).

use std::time::Instant;

use romevi_script::Blast;
use romevi_session::blast::{Burning, Explosion, Ignition, Launch, Refusal};
use romevi_session::entity::{EntityId, Kind};
use romevi_session::packet::ToServer;
use romevi_session::resource::Event;
use romevi_session::{Error, PlayerId};
use serde_json::{Value, json};

use super::{
    Book, EXPLOSION_RANGE, FIRE_RANGE, MAX_CLAIM_SCALE, PROJECTILE_RANGE, distance, path_distance,
};
use crate::app::{Hub, Lobby, Requester};
use crate::world::fights::{self, Death};
use crate::{app::ops::fights::watchers, world::decisions::Decisions};

pub(crate) const EXPLOSION: &str = "romevi:explosion";
pub(crate) const PROJECTILE: &str = "romevi:projectile";
pub(crate) const FIRE: &str = "romevi:fire";
pub(crate) const REFUSED: &str = "romevi:blastRefused";

/// An explosion the server decided.
struct Boom {
    at: [f32; 3],
    kind: u32,
    scale: f32,
    attacker: Option<PlayerId>,
    weapon: u32,
    /// The server's id of the launch it ends; 0 for none.
    projectile: u64,
    vehicle: Option<u64>,
    /// The server's time distances are judged at.
    seen: u32,
    /// The routing bucket it went off in.
    bucket: u32,
}

/// What a decision needs of the moment.
#[derive(Clone, Copy)]
struct Moment {
    now: Instant,
    clock: u32,
    window: u32,
}

fn id_or_zero(player: Option<PlayerId>) -> u64 {
    player.map_or(0, PlayerId::get)
}

fn id_or_null(player: Option<PlayerId>) -> Value {
    player.map_or(Value::Null, |p| json!(p.get()))
}

fn event(name: &str, body: Value) -> Option<Event> {
    Event::new(name, vec![body]).ok()
}

impl Hub {
    /// Whether `id` is in the server's world (its seat taken, its game in the world, spawned
    /// where the server spawns).
    fn blast_in_world(&self, lobby: &Lobby, id: PlayerId) -> bool {
        let requires_spawn = self.requires_spawn();
        lobby.seats.get(&id).is_some_and(|seat| {
            seat.left.is_none()
                && seat.loaded == Some(lobby.world_epoch)
                && (!requires_spawn || seat.spawned)
        })
    }

    /// Where `id` is now, when in the world.
    fn blast_place(&self, lobby: &Lobby, id: PlayerId) -> Option<[f32; 3]> {
        lobby
            .pose(id)
            .filter(|_| self.blast_in_world(lobby, id))
            .map(|pose| pose.position())
    }

    /// Where `id` is now, when in the world and alive.
    fn blast_alive(&self, lobby: &Lobby, id: PlayerId) -> Option<[f32; 3]> {
        self.blast_place(lobby, id)
            .filter(|_| lobby.seats.get(&id).is_some_and(|s| !s.standing.dead()))
    }

    /// The routing bucket `id` is in; bucket 0 for nobody.
    fn blast_bucket(lobby: &Lobby, id: Option<PlayerId>) -> u32 {
        id.map_or(0, |id| lobby.entities.routing.bucket_of(id))
    }

    /// The games in the world of routing bucket `bucket` near `at` by `near`, but `except`'s.
    fn blast_audience(
        &self,
        lobby: &Lobby,
        bucket: u32,
        except: Option<PlayerId>,
        near: impl Fn([f32; 3]) -> bool,
    ) -> Vec<PlayerId> {
        lobby
            .seats
            .keys()
            .copied()
            .filter(|id| Some(*id) != except)
            .filter(|id| lobby.entities.routing.bucket_of(*id) == bucket)
            .filter(|id| self.blast_place(lobby, *id).is_some_and(&near))
            .collect()
    }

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

    fn moment(&self) -> Moment {
        Moment {
            now: Instant::now(),
            clock: self.clock(),
            window: self.rewind_window(),
        }
    }

    /// The claimer's seat on this connection, and a claim within the rate.
    fn blast_claimer(
        &self,
        lobby: &Lobby,
        book: &mut Book,
        member: &Requester,
        now: Instant,
    ) -> Result<(), Error> {
        lobby
            .seats
            .get(&member.id)
            .filter(|seat| seat.connection == member.connection && seat.left.is_none())
            .ok_or(Error::Key)?;
        book.prune(|id| lobby.seats.contains_key(&id));
        if book.claim(member.id, now) {
            Ok(())
        } else {
            Err(Error::Rate)
        }
    }

    fn explosion_claim(&self, member: &Requester, claim: &Explosion) -> Result<(), Error> {
        let moment = self.moment();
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
            crate::driving::told(
                vec![crate::world::entities::Happening::Destroyed { entity: id }],
                &mut decisions,
            );
        }
        self.send(decisions);
        Ok(())
    }

    fn launch_claim(&self, member: &Requester, claim: &Launch) -> Result<(), Error> {
        let moment = self.moment();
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
        self.send(decisions);
        Ok(())
    }

    fn fire_claim(&self, member: &Requester, claim: &Ignition) -> Result<(), Error> {
        let moment = self.moment();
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
        self.send(decisions);
        Ok(())
    }

    /// `player`'s game says its player started or stopped burning (`blast.burning`). A start
    /// is judged as a fire on them; one the server had no burn for is shown in the games near
    /// them and told to resources, as a fire they caught.
    fn burning_claim(&self, member: &Requester, burning: bool) -> Result<(), Error> {
        let moment = self.moment();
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
        self.send(decisions);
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

    /// The orders and the resources' event of a fire the server took. `by`: the claimer, whose
    /// game is not ordered, and the source the resources are told.
    #[allow(clippy::too_many_arguments)]
    fn fire_orders(
        &self,
        lobby: &Lobby,
        decisions: &mut Decisions,
        (at, bucket): ([f32; 3], u32),
        owner: Option<PlayerId>,
        player: Option<PlayerId>,
        vehicle: Option<u64>,
        weapon: u32,
        (except, source): (Option<PlayerId>, u64),
    ) {
        let audience = self.blast_audience(lobby, bucket, except, |place| {
            distance(place, at) <= FIRE_RANGE
        });
        if let Some(order) = event(
            FIRE,
            json!({
                "at": at,
                "owner": id_or_zero(owner),
                "player": id_or_zero(player),
                "vehicle": vehicle.unwrap_or(0),
                "weapon": weapon,
            }),
        ) {
            decisions.order(audience, &order);
        }
        if let Some(told) = event(
            FIRE,
            json!({
                "x": at[0], "y": at[1], "z": at[2],
                "owner": id_or_null(owner),
                "player": id_or_null(player),
                "vehicle": vehicle,
                "weapon": weapon,
            }),
        ) {
            decisions.resources.push((source, told));
        }
    }

    /// An explosion the server took: shown in the games in range but `except`'s, the damage
    /// to every player near it, and the resources told.
    fn explode(
        &self,
        lobby: &mut Lobby,
        book: &mut Book,
        decisions: &mut Decisions,
        boom: &Boom,
        except: Option<PlayerId>,
        moment: Moment,
    ) {
        let audience = self.blast_audience(lobby, boom.bucket, except, |place| {
            distance(place, boom.at) <= EXPLOSION_RANGE
        });
        if let Some(order) = event(
            EXPLOSION,
            json!({
                "kind": boom.kind,
                "at": boom.at,
                "scale": boom.scale,
                "owner": id_or_zero(boom.attacker),
                "weapon": boom.weapon,
                "projectile": boom.projectile,
                "vehicle": boom.vehicle.unwrap_or(0),
            }),
        ) {
            decisions.order(audience, &order);
        }
        if let Some(told) = event(
            EXPLOSION,
            json!({
                "type": boom.kind,
                "x": boom.at[0], "y": boom.at[1], "z": boom.at[2],
                "scale": boom.scale,
                "owner": id_or_null(boom.attacker),
                "weapon": boom.weapon,
                "projectile": boom.projectile != 0,
                "vehicle": boom.vehicle,
            }),
        ) {
            decisions.resources.push((id_or_zero(except), told));
        }
        let kind = book.rules.kind(boom.kind);
        if kind.burns {
            book.add_fire_in(boom.at, boom.bucket, boom.attacker, boom.weapon, moment.now);
        }
        // Each player in the world of its bucket, where the claimer saw them (within the
        // rewind window).
        let when = fights::rewound(boom.seen, moment.clock, moment.window);
        let victims: Vec<(PlayerId, f32)> = lobby
            .seats
            .iter()
            .filter(|(_, seat)| !seat.standing.dead())
            .filter(|(id, _)| lobby.entities.routing.bucket_of(**id) == boom.bucket)
            .filter_map(|(id, seat)| {
                let now = self.blast_place(lobby, *id)?;
                let then = seat.standing.history.at(when).unwrap_or(now);
                let points = kind.points(distance(then, boom.at), boom.scale);
                (points > 0.0).then_some((*id, points))
            })
            .collect();
        for (victim, points) in victims {
            self.blast_harm(
                lobby,
                decisions,
                victim,
                points,
                (boom.attacker, boom.weapon),
                "explosion",
                moment.now,
            );
        }
    }

    /// Take `points` (of a 100-point bar) from `victim` for an explosion or fire, under the
    /// resources' fight rules: ordered, and told to resources.
    #[allow(clippy::too_many_arguments)]
    fn blast_harm(
        &self,
        lobby: &mut Lobby,
        decisions: &mut Decisions,
        victim: PlayerId,
        points: f32,
        (attacker, weapon): (Option<PlayerId>, u32),
        cause: &str,
        now: Instant,
    ) {
        let Some(place) = self.blast_place(lobby, victim) else {
            return;
        };
        {
            let rules = self.rules.lock().unwrap_or_else(|e| e.into_inner());
            if rules.safe(place) {
                return;
            }
            if let Some(attacker) = attacker
                && attacker != victim
                && !rules.friendly_fire
                && rules.teammates(attacker, victim)
            {
                return;
            }
        }
        let Some(seat) = lobby.seats.get_mut(&victim) else {
            return;
        };
        if seat.standing.dead() {
            return;
        }
        let (_, max) = seat.standing.health();
        let amount = points / 100.0 * max;
        let (health, killed) = seat.standing.harm(amount, attacker, weapon, now);
        let watchers = watchers(lobby, victim, attacker.unwrap_or(victim));
        if let Some(order) = event(
            fights::DAMAGE,
            json!({
                "target": victim.get(),
                "attacker": id_or_zero(attacker),
                "weapon": weapon,
                "damage": amount,
                "health": health,
                "dead": killed,
                "bone": 0,
                "cause": cause,
            }),
        ) {
            decisions.order(watchers, &order);
        }
        if let Some(told) = event(
            fights::PLAYER_DAMAGED,
            json!({
                "attacker": id_or_null(attacker),
                "weapon": weapon,
                "damage": amount,
                "health": health,
                "bone": 0,
                "part": null,
                "cause": cause,
            }),
        ) {
            decisions.resources.push((victim.get(), told));
        }
        if killed {
            fights::died(
                decisions,
                victim,
                Death {
                    killer: attacker,
                    weapon,
                    bone: 0,
                },
                None,
            );
        }
    }

    /// A resource's rule or order (`romevi_script::Blast`).
    pub(crate) fn blast_order(&self, resource: &str, blast: Blast) {
        let moment = self.moment();
        let mut decisions = Decisions::default();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let mut book = self.blasts.lock().unwrap_or_else(|e| e.into_inner());
            let present = |lobby: &Lobby, id: Option<u64>| {
                id.map(PlayerId::new)
                    .filter(|id| lobby.seats.contains_key(id))
            };
            match blast {
                Blast::Explode {
                    at,
                    kind,
                    scale,
                    owner,
                } => {
                    let attacker = present(&lobby, owner);
                    let boom = Boom {
                        at,
                        kind,
                        scale,
                        attacker,
                        weapon: 0,
                        projectile: 0,
                        vehicle: None,
                        seen: moment.clock,
                        // The owner's bucket; bucket 0 without one.
                        bucket: Self::blast_bucket(&lobby, attacker),
                    };
                    self.explode(&mut lobby, &mut book, &mut decisions, &boom, None, moment);
                }
                Blast::Ignite { at, owner, player } => {
                    let owner = present(&lobby, owner);
                    match player.map(PlayerId::new) {
                        Some(target) => {
                            // Only a player in the world, alive, is set alight.
                            if let Some(place) = self.blast_alive(&lobby, target) {
                                book.ignite(target, owner, 0, moment.now);
                                self.fire_orders(
                                    &lobby,
                                    &mut decisions,
                                    (place, Self::blast_bucket(&lobby, Some(target))),
                                    owner,
                                    Some(target),
                                    None,
                                    0,
                                    (None, 0),
                                );
                            }
                        }
                        None => {
                            let bucket = Self::blast_bucket(&lobby, owner);
                            book.add_fire_in(at, bucket, owner, 0, moment.now);
                            self.fire_orders(
                                &lobby,
                                &mut decisions,
                                (at, bucket),
                                owner,
                                None,
                                None,
                                0,
                                (None, 0),
                            );
                        }
                    }
                }
                rule => book.rules.change(resource, &rule),
            }
        }
        self.send(decisions);
    }

    /// After `player`'s sync: the fire near them and their burn. Nothing to do (and no lock of
    /// the lobby) while no fire is kept and no one burns.
    pub(crate) fn exposure(&self, player: PlayerId) {
        if self.blasts.lock().map(|book| book.quiet()).unwrap_or(true) {
            return;
        }
        let now = Instant::now();
        let mut decisions = Decisions::default();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let mut book = self.blasts.lock().unwrap_or_else(|e| e.into_inner());
            let place = self.blast_alive(&lobby, player);
            let bucket = Self::blast_bucket(&lobby, Some(player));
            let exposure = book.exposure_in(player, bucket, place, now);
            if let (Some((owner, weapon)), Some(place)) = (exposure.caught, place) {
                // Every game near shows them burning, their own too.
                self.fire_orders(
                    &lobby,
                    &mut decisions,
                    (place, bucket),
                    owner,
                    Some(player),
                    None,
                    weapon,
                    (None, 0),
                );
            }
            // A game without its hooks hurts its player with its own fire, the server's
            // orders included: the server adds none.
            if let Some((points, owner, weapon)) = exposure.damage
                && book.hooks_on(player)
            {
                self.blast_harm(
                    &mut lobby,
                    &mut decisions,
                    player,
                    points,
                    (owner, weapon),
                    "fire",
                    now,
                );
            }
        }
        self.send(decisions);
    }
}

/// The shared vehicle a game says exploded or caught fire, by the registry (phase 2): it exists,
/// is a vehicle, and `claimer`'s game simulates it. Its health and wreck are that game's word.
fn vehicle_claim(lobby: &Lobby, claimer: PlayerId, vehicle: u64) -> Result<EntityId, Refusal> {
    EntityId::new(vehicle)
        .and_then(|id| lobby.entities.get(id))
        .filter(|entity| entity.kind == Kind::Vehicle && entity.simulator == Some(claimer))
        .map(|entity| entity.id)
        .ok_or(Refusal::Vehicle)
}

/// Tell the claimer its claim was not taken.
fn refuse(decisions: &mut Decisions, claimer: PlayerId, claim: &str, refusal: Refusal, id: u64) {
    if let Some(order) = event(
        REFUSED,
        json!({"claim": claim, "code": refusal as u32, "id": id}),
    ) {
        decisions.order([claimer], &order);
    }
}
