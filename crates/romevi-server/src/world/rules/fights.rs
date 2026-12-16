// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The fight referee (`crate::world::fights` holds the rules and the orders): a game's shot
//! judged and its hit taken, a resource's health, a death a game reported.
use std::time::Instant;

use romevi_session::entity::EntityId;
use romevi_session::packet::Hit;
use romevi_session::resource::Event;
use romevi_session::{Error, PlayerId};
use serde_json::json;

use crate::world::decisions::Decisions;
use crate::world::fights::{
    self, Claim, DAMAGE, Death, FULL_HEALTH_POINTS, Fighter, PLAYER_DAMAGED, REFUSED, Refusal,
    Shot, died, part,
};
use crate::world::roster::{Requester, Sight};
use crate::world::{Moment, World};

impl<L: Sight> World<L> {
    /// Who is told about player `target`: its own game, `other`'s, and every game that has it
    /// in view.
    pub(crate) fn watchers(&self, target: PlayerId, other: PlayerId) -> Vec<PlayerId> {
        let mut watchers = vec![target, other];
        watchers.extend(
            self.seats
                .iter()
                .filter(|(_, seat)| seat.link.shows(target))
                .map(|(id, _)| *id),
        );
        watchers.sort();
        watchers.dedup();
        watchers
    }

    /// A shot from `member`'s game (`fight.shot`): its player's, or (`claim.shooter`) a shared
    /// ped's that game simulates, judged with the hit-rewind `window` (ms). The target is a
    /// player, or a shared ped by its entity id (`crate::world::peds`).
    pub(crate) fn shot(
        &mut self,
        member: &Requester,
        claim: Claim,
        moment: Moment,
        window: u32,
    ) -> Result<Decisions, Error> {
        let mut decisions = Decisions::default();
        let shooter = match claim.shooter {
            None => None,
            Some(id) => Some(EntityId::new(u64::from(id)).ok_or(Error::BadFrame)?),
        };
        self.rate_shot(member, shooter, moment.now)?;
        let Some(hit) = claim.hit else {
            return Ok(decisions);
        };
        let shot = Shot {
            seen: claim.seen,
            weapon: claim.weapon,
            origin: claim.origin,
            direction: claim.direction,
            hit,
        };
        let attacker = shooter.map_or(member.id.get(), |ped| u64::from(ped.get()));
        let verdict = self
            .verdict(member, shooter, &shot, moment.requires_spawn)
            .and_then(|(by, on)| {
                fights::judge(&shot, moment.clock, window, &by, &on, &self.fight_rules)
            });
        self.take_verdict(
            member.id,
            (attacker, claim.weapon),
            hit,
            verdict,
            moment.now,
            &mut decisions,
        )?;
        Ok(decisions)
    }

    /// A resource sets player `id`'s health (`player.Health`) to `health` (the game's units, at
    /// most their maximum), ordered to the games that see them as damage is; at 0 they die,
    /// nobody's kill, and resources hear of it. Refused for a player not here or dead.
    pub(crate) fn set_player_health(
        &mut self,
        id: PlayerId,
        health: f32,
        now: Instant,
    ) -> Result<Decisions, &'static str> {
        let mut decisions = Decisions::default();
        let seat = self
            .seats
            .get_mut(&id)
            .filter(|seat| seat.left.is_none())
            .ok_or("no such player")?;
        let (health, killed) = seat
            .standing
            .set(health, now)
            .ok_or("dead (player:Spawn brings them back), or not a number")?;
        let watchers = self.watchers(id, id);
        if let Ok(event) = Event::new(
            DAMAGE,
            vec![json!({
                "target": id.get(),
                "attacker": 0,
                "weapon": 0,
                "damage": 0.0,
                "health": health,
                "dead": killed,
                "bone": 0,
            })],
        ) {
            decisions.order(watchers, &event);
        }
        if killed {
            died(
                &mut decisions,
                id,
                Death {
                    killer: None,
                    weapon: 0,
                    bone: 0,
                },
                None,
            );
        }
        Ok(decisions)
    }

    /// A death the player's own game reported (its world killed them): ordered to the games
    /// that see them, and told to resources.
    pub(crate) fn reported_death(&self, player: PlayerId, death: Death) -> Decisions {
        let mut decisions = Decisions::default();
        let watchers = self.watchers(player, player);
        died(&mut decisions, player, death, Some(watchers));
        decisions
    }

    /// A game shoots no faster than any weapon can: its player (`member`, holding their seat),
    /// and each of its peds (`shooter`).
    fn rate_shot(
        &mut self,
        member: &Requester,
        shooter: Option<EntityId>,
        now: Instant,
    ) -> Result<(), Error> {
        let seat = self
            .seats
            .get_mut(&member.id)
            .filter(|seat| seat.held_by(member))
            .ok_or(Error::Key)?;
        let rated = match shooter {
            None => seat.standing.shoot(now),
            Some(ped) => self
                .entities
                .get_mut(ped)
                .is_none_or(|entity| crate::world::peds::shoot(&mut entity.life, now)),
        };
        if !rated {
            return Err(Error::Rate);
        }
        Ok(())
    }

    /// Whether player `id` is in the fight's world: seated, the current world loaded and, where
    /// the server spawns, spawned.
    fn fighting(&self, id: PlayerId, requires_spawn: bool) -> bool {
        self.seats.get(&id).is_some_and(|seat| {
            seat.left.is_none()
                && seat.loaded == Some(self.world_epoch)
                && (!requires_spawn || seat.spawned)
        })
    }

    /// One side of a fight in routing bucket `bucket`: a shared ped by its entity id, or a
    /// player.
    fn fighter(&self, bucket: u32, id: u64, requires_spawn: bool) -> Option<Fighter<'_>> {
        if self.entities.bucket_of(PlayerId::new(id)) != bucket {
            return None;
        }
        match EntityId::new(id) {
            Some(ped) => crate::world::peds::fighter(&self.entities, ped),
            None => {
                let player = PlayerId::new(id);
                let pose = self
                    .pose(player)
                    .filter(|_| self.fighting(player, requires_spawn));
                self.seats.get(&player).map(|seat| {
                    Fighter::player(player, &seat.standing, pose.map(|pose| pose.position()))
                })
            }
        }
    }

    /// Who fights whom in a shot, or why there is no such fight: the shooter (`member`'s
    /// player, or a ped their game simulates) and the target, both in the claiming game's
    /// routing bucket.
    fn verdict(
        &self,
        member: &Requester,
        shooter: Option<EntityId>,
        shot: &Shot,
        requires_spawn: bool,
    ) -> Result<(Fighter<'_>, Fighter<'_>), Refusal> {
        let attacker = shooter.map_or(member.id.get(), |ped| u64::from(ped.get()));
        // A fight is within one routing bucket: the claiming game's.
        let bucket = self.entities.routing.bucket_of(member.id);
        // A ped's shot is its simulating game's to claim.
        let simulates = shooter.is_none_or(|ped| {
            self.entities.get(ped).is_some_and(|entity| {
                entity.kind == romevi_session::entity::Kind::Ped
                    && entity.simulator == Some(member.id)
            })
        });
        let by = self
            .fighter(bucket, attacker, requires_spawn)
            .filter(|_| simulates);
        match (by, self.fighter(bucket, shot.hit.target, requires_spawn)) {
            (None, _) => Err(Refusal::Shooter),
            (_, None) => Err(Refusal::Target),
            (Some(_), Some(_))
                if crate::world::peds::invincible(&self.entities, shot.hit.target) =>
            {
                Err(Refusal::Invincible)
            }
            (Some(by), Some(on)) => Ok((by, on)),
        }
    }

    /// What a judged shot does: refused, the shooter's game is told why; taken, the target (a
    /// shared ped or a player) is hurt.
    fn take_verdict(
        &mut self,
        claimant: PlayerId,
        (attacker, weapon): (u64, u32),
        hit: Hit,
        verdict: Result<f32, Refusal>,
        now: Instant,
        decisions: &mut Decisions,
    ) -> Result<(), Error> {
        match verdict {
            Err(refusal) => {
                if let Ok(event) = Event::new(
                    REFUSED,
                    vec![json!({"target": hit.target, "code": refusal as u32})],
                ) {
                    decisions.order([claimant], &event);
                }
            }
            Ok(points) => match EntityId::new(hit.target) {
                Some(ped) => self.hurt_ped(
                    ped,
                    crate::world::peds::Blow {
                        attacker,
                        claimant,
                        weapon,
                        points,
                        bone: hit.bone,
                    },
                    now,
                    decisions,
                ),
                None => {
                    self.hurt_player(claimant, (attacker, weapon), hit, points, now, decisions)?
                }
            },
        }
        Ok(())
    }

    /// A hit the referee took on a player: their health lowered, the games that see them
    /// ordered, resources told, and the death if it killed.
    fn hurt_player(
        &mut self,
        claimant: PlayerId,
        (attacker, weapon): (u64, u32),
        hit: Hit,
        points: f32,
        now: Instant,
        decisions: &mut Decisions,
    ) -> Result<(), Error> {
        let target = PlayerId::new(hit.target);
        let seat = self.seats.get_mut(&target).ok_or(Error::Key)?;
        let (_, max) = seat.standing.health();
        let amount = points / FULL_HEALTH_POINTS * max;
        let (health, killed) =
            seat.standing
                .harm(amount, Some(PlayerId::new(attacker)), weapon, now);
        let watchers = self.watchers(target, claimant);
        if let Ok(event) = Event::new(
            DAMAGE,
            vec![json!({
                "target": target.get(),
                "attacker": attacker,
                "weapon": weapon,
                "damage": amount,
                "health": health,
                "dead": killed,
                "bone": hit.bone,
            })],
        ) {
            decisions.order(watchers, &event);
        }
        if let Ok(event) = Event::new(
            PLAYER_DAMAGED,
            vec![json!({
                "attacker": attacker,
                "weapon": weapon,
                "damage": amount,
                "health": health,
                "bone": hit.bone,
                "part": part(hit.bone),
            })],
        ) {
            decisions.resources.push((target.get(), event));
        }
        if killed {
            died(
                decisions,
                target,
                Death {
                    killer: Some(PlayerId::new(attacker)),
                    weapon,
                    bone: hit.bone,
                },
                None,
            );
        }
        Ok(())
    }
}
