// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a blast does: shown in the games in range, the damage to the players near it, fire
//! and burns, and the resources told.
use std::time::Instant;

use romevi_script::Blast;
use romevi_session::PlayerId;
use serde_json::json;

use super::{Boom, Timing};
use crate::world::blasts::orders::{EXPLOSION, FIRE, event, id_or_null, id_or_zero};
use crate::world::blasts::{EXPLOSION_RANGE, FIRE_RANGE, Kind, distance};
use crate::world::decisions::Decisions;
use crate::world::fights::{self, Death};
use crate::world::roster::Sight;
use crate::world::{Moment, World};

impl<L: Sight> World<L> {
    /// The orders and the resources' event of a fire the server took. `by`: the claimer, whose
    /// game is not ordered, and the source the resources are told.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn fire_orders(
        &self,
        decisions: &mut Decisions,
        (at, bucket): ([f32; 3], u32),
        owner: Option<PlayerId>,
        player: Option<PlayerId>,
        vehicle: Option<u64>,
        weapon: u32,
        (except, source): (Option<PlayerId>, u64),
        requires_spawn: bool,
    ) {
        let audience = self.blast_audience(bucket, except, requires_spawn, |place| {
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
        &mut self,
        decisions: &mut Decisions,
        boom: &Boom,
        except: Option<PlayerId>,
        timing: Timing,
    ) {
        let spawn = timing.moment.requires_spawn;
        let audience = self.blast_audience(boom.bucket, except, spawn, |place| {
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
        let kind = self.blasts.rules.kind(boom.kind);
        if kind.burns {
            self.blasts.add_fire_in(
                boom.at,
                boom.bucket,
                boom.attacker,
                boom.weapon,
                timing.moment.now,
            );
        }
        for (victim, points) in self.explosion_victims(boom, &kind, timing) {
            self.blast_harm(
                decisions,
                victim,
                points,
                (boom.attacker, boom.weapon),
                "explosion",
                (timing.moment.now, spawn),
            );
        }
    }

    /// The players an explosion hurts, and by how many points: each player alive in the world
    /// of its bucket, where the claimer saw them (within the rewind window).
    fn explosion_victims(&self, boom: &Boom, kind: &Kind, timing: Timing) -> Vec<(PlayerId, f32)> {
        let when = fights::rewound(boom.seen, timing.moment.clock, timing.window);
        self.seats
            .iter()
            .filter(|(_, seat)| !seat.standing.dead())
            .filter(|(id, _)| self.entities.routing.bucket_of(**id) == boom.bucket)
            .filter_map(|(id, seat)| {
                let now = self.blast_place(*id, timing.moment.requires_spawn)?;
                let then = seat.standing.history.at(when).unwrap_or(now);
                let points = kind.points(distance(then, boom.at), boom.scale);
                (points > 0.0).then_some((*id, points))
            })
            .collect()
    }

    /// Whether the resources' fight rules keep `victim`, at `place`, from `attacker`'s blast: a
    /// safe zone, or a teammate without friendly fire.
    fn blast_spared(&self, place: [f32; 3], victim: PlayerId, attacker: Option<PlayerId>) -> bool {
        let rules = &self.fight_rules;
        rules.safe(place)
            || attacker.is_some_and(|attacker| {
                attacker != victim && !rules.friendly_fire && rules.teammates(attacker, victim)
            })
    }

    /// Take `points` (of a 100-point bar) from `victim` for an explosion or fire, under the
    /// resources' fight rules: ordered, and told to resources.
    fn blast_harm(
        &mut self,
        decisions: &mut Decisions,
        victim: PlayerId,
        points: f32,
        (attacker, weapon): (Option<PlayerId>, u32),
        cause: &str,
        (now, requires_spawn): (Instant, bool),
    ) {
        let Some(place) = self.blast_place(victim, requires_spawn) else {
            return;
        };
        if self.blast_spared(place, victim, attacker) {
            return;
        }
        let Some(seat) = self.seats.get_mut(&victim) else {
            return;
        };
        if seat.standing.dead() {
            return;
        }
        let (_, max) = seat.standing.health();
        let amount = points / crate::world::fights::FULL_HEALTH_POINTS * max;
        let (health, killed) = seat.standing.harm(amount, attacker, weapon, now);
        let watchers = self.watchers(victim, attacker.unwrap_or(victim));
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

    /// A resource's rule or order (`romevi_script::Blast`), `resource`'s.
    pub(crate) fn blast_order(
        &mut self,
        resource: &str,
        blast: Blast,
        timing: Timing,
    ) -> Decisions {
        let mut decisions = Decisions::default();
        let present = |world: &Self, id: Option<u64>| {
            id.map(PlayerId::new)
                .filter(|id| world.seats.contains_key(id))
        };
        match blast {
            Blast::Explode {
                at,
                kind,
                scale,
                owner,
            } => {
                let attacker = present(self, owner);
                let boom = Boom {
                    at,
                    kind,
                    scale,
                    attacker,
                    weapon: 0,
                    projectile: 0,
                    vehicle: None,
                    seen: timing.moment.clock,
                    // The owner's bucket; bucket 0 without one.
                    bucket: self.blast_bucket(attacker),
                };
                self.explode(&mut decisions, &boom, None, timing);
            }
            Blast::Ignite { at, owner, player } => {
                let owner = present(self, owner);
                let fire = (at, owner, player.map(PlayerId::new));
                self.resource_fire(&mut decisions, fire, timing);
            }
            rule => self.blasts.rules.change(resource, &rule),
        }
        decisions
    }

    /// A resource's fire: on `player` (only one in the world, alive, is set alight), or at `at`
    /// without one; `owner`'s.
    fn resource_fire(
        &mut self,
        decisions: &mut Decisions,
        (at, owner, player): ([f32; 3], Option<PlayerId>, Option<PlayerId>),
        timing: Timing,
    ) {
        let (now, spawn) = (timing.moment.now, timing.moment.requires_spawn);
        match player {
            Some(target) => {
                if let Some(place) = self.blast_alive(target, spawn) {
                    self.blasts.ignite(target, owner, 0, now);
                    let bucket = self.blast_bucket(Some(target));
                    self.fire_orders(
                        decisions,
                        (place, bucket),
                        owner,
                        Some(target),
                        None,
                        0,
                        (None, 0),
                        spawn,
                    );
                }
            }
            None => {
                let bucket = self.blast_bucket(owner);
                self.blasts.add_fire_in(at, bucket, owner, 0, now);
                self.fire_orders(
                    decisions,
                    (at, bucket),
                    owner,
                    None,
                    None,
                    0,
                    (None, 0),
                    spawn,
                );
            }
        }
    }

    /// After `player`'s sync: the fire near them and their burn. Nothing while no fire is kept
    /// and no one burns.
    pub(crate) fn exposure(&mut self, player: PlayerId, moment: Moment) -> Decisions {
        let mut decisions = Decisions::default();
        if self.blasts.quiet() {
            return decisions;
        }
        let (now, spawn) = (moment.now, moment.requires_spawn);
        let place = self.blast_alive(player, spawn);
        let bucket = self.blast_bucket(Some(player));
        let exposure = self.blasts.exposure_in(player, bucket, place, now);
        if let (Some((owner, weapon)), Some(place)) = (exposure.caught, place) {
            // Every game near shows them burning, their own too.
            self.fire_orders(
                &mut decisions,
                (place, bucket),
                owner,
                Some(player),
                None,
                weapon,
                (None, 0),
                spawn,
            );
        }
        // A game without its hooks hurts its player with its own fire, the server's orders
        // included: the server adds none.
        if let Some((points, owner, weapon)) = exposure.damage
            && self.blasts.hooks_on(player)
        {
            self.blast_harm(
                &mut decisions,
                player,
                points,
                (owner, weapon),
                "fire",
                (now, spawn),
            );
        }
        decisions
    }
}
