// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a blast does: shown in the games in range, the damage to the players near it, fire
//! and burns, and the resources told.
use std::time::Instant;

use romevi_script::Blast;
use romevi_session::PlayerId;
use serde_json::json;

use super::{Boom, Moment};
use crate::app::ops::fights::watchers;
use crate::app::{Hub, Lobby};
use crate::world::blasts::orders::{EXPLOSION, FIRE, event, id_or_null, id_or_zero};
use crate::world::blasts::{Book, EXPLOSION_RANGE, FIRE_RANGE, Kind, distance};
use crate::world::decisions::Decisions;
use crate::world::fights::{self, Death};

impl Hub {
    /// The orders and the resources' event of a fire the server took. `by`: the claimer, whose
    /// game is not ordered, and the source the resources are told.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn fire_orders(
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
    pub(super) fn explode(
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
        for (victim, points) in self.explosion_victims(lobby, boom, &kind, moment) {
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

    /// The players an explosion hurts, and by how many points: each player alive in the world
    /// of its bucket, where the claimer saw them (within the rewind window).
    fn explosion_victims(
        &self,
        lobby: &Lobby,
        boom: &Boom,
        kind: &Kind,
        moment: Moment,
    ) -> Vec<(PlayerId, f32)> {
        let when = fights::rewound(boom.seen, moment.clock, moment.window);
        lobby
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
            .collect()
    }

    /// Whether the resources' fight rules keep `victim`, at `place`, from `attacker`'s blast: a
    /// safe zone, or a teammate without friendly fire.
    fn blast_spared(&self, place: [f32; 3], victim: PlayerId, attacker: Option<PlayerId>) -> bool {
        let rules = self.rules.lock().unwrap_or_else(|e| e.into_inner());
        rules.safe(place)
            || attacker.is_some_and(|attacker| {
                attacker != victim && !rules.friendly_fire && rules.teammates(attacker, victim)
            })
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
        if self.blast_spared(place, victim, attacker) {
            return;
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
        let moment = self.blast_moment();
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
                    let fire = (at, owner, player.map(PlayerId::new));
                    self.resource_fire(&lobby, &mut book, &mut decisions, fire, moment.now);
                }
                rule => book.rules.change(resource, &rule),
            }
        }
        self.dispatch(decisions);
    }

    /// A resource's fire: on `player` (only one in the world, alive, is set alight), or at `at`
    /// without one; `owner`'s.
    fn resource_fire(
        &self,
        lobby: &Lobby,
        book: &mut Book,
        decisions: &mut Decisions,
        (at, owner, player): ([f32; 3], Option<PlayerId>, Option<PlayerId>),
        now: Instant,
    ) {
        match player {
            Some(target) => {
                if let Some(place) = self.blast_alive(lobby, target) {
                    book.ignite(target, owner, 0, now);
                    self.fire_orders(
                        lobby,
                        decisions,
                        (place, Self::blast_bucket(lobby, Some(target))),
                        owner,
                        Some(target),
                        None,
                        0,
                        (None, 0),
                    );
                }
            }
            None => {
                let bucket = Self::blast_bucket(lobby, owner);
                book.add_fire_in(at, bucket, owner, 0, now);
                self.fire_orders(
                    lobby,
                    decisions,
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
        self.dispatch(decisions);
    }
}
