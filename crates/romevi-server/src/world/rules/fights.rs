// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The fight referee (`crate::world::fights` holds the rules and the orders): a game's shot
//! judged and its hit taken, a resource's health and armour, a death a game reported.
use std::time::Instant;

use romevi_session::entity::EntityId;
use romevi_session::order::{Armour, Damage, Order, Refused};
use romevi_session::packet::Hit;
use romevi_session::{Error, PlayerId};

use crate::world::decisions::Decisions;
use crate::world::fights::{self, Claim, Death, Fighter, Refusal, Shot, ShotRules, died};
use crate::world::roster::{Requester, Sight};
use crate::world::rules::shots::Fired;
use crate::world::rules::sight::{judged_at, place_then};
use crate::world::sight::{Settings, Subject, loud};
use crate::world::{Moment, World};

/// A shot's line is kept when it left this near who fired it (they may be in a fast vehicle).
const RAY_ORIGIN: f32 = 25.0;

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
    /// ped's that game simulates, judged with the hit-rewind `window` (ms), then the cover checks
    /// of `sight` (`World::cover`) and the owner's `rules` of shots. The target is a player, or
    /// a shared ped by its entity id (`crate::world::peds`).
    pub(crate) fn shot(
        &mut self,
        member: &Requester,
        claim: Claim,
        moment: Moment,
        (window, sight, rules): (u32, &Settings, ShotRules),
    ) -> Result<Decisions, Error> {
        let mut decisions = Decisions::default();
        let shooter = match claim.shooter {
            None => None,
            Some(id) => Some(EntityId::new(u64::from(id)).ok_or(Error::BadFrame)?),
        };
        self.rate_shot(member, shooter, moment.now)?;
        let fired = self.note_shot(member.id, shooter, &claim, moment.now);
        self.keep_pouch(member.id, moment.now, false, &mut decisions);
        // Every shot of the player's own is heard by `Player.OnShot`, before it is judged; not one
        // of a spectator, or of a player out of the world.
        if shooter.is_none()
            && self.fighting(member.id, moment.requires_spawn)
            && let Some(event) =
                fights::aim::shot_event(claim.weapon, (claim.origin, claim.direction), claim.hit)
        {
            decisions.resources.push((member.id.get(), event));
        }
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
        let judged = self
            .verdict(member, shooter, &shot, moment.requires_spawn)
            .and_then(|(by, on)| {
                let points =
                    fights::judge(&shot, moment.clock, window, &by, &on, &self.fight_rules)?;
                Ok((points, place_then(&on, judged_at(&shot, moment, window))))
            });
        let verdict = judged.and_then(|(points, then)| {
            let fits = (moment, window);
            self.cover(member.id, &shot, then, (moment, window, sight))?;
            // What a hit of the player's own has to fit besides.
            if let Some(fired) = fired {
                self.shot_fits(&mut decisions, (member.id, fired), &shot, fits, rules)?;
            }
            Ok(points)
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
        let armour = seat.standing.armour();
        self.pose_changed();
        let watchers = self.watchers(id, id);
        let order = Order::Damage(Damage {
            target: id.get(),
            attacker: 0,
            weapon: 0,
            damage: 0.0,
            health,
            dead: killed,
            bone: 0,
            cause: None,
            armour: Some(armour),
        });
        decisions.order(watchers, &order);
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

    /// Player `id`'s armour as the server keeps it (the game's units); none for a player not
    /// here.
    pub(crate) fn player_armour(&self, id: PlayerId) -> Option<f32> {
        let seat = self.seats.get(&id).filter(|seat| seat.left.is_none())?;
        Some(seat.standing.armour())
    }

    /// A resource sets player `id`'s armour (`player:SetArmour`) to `armour` (the game's units,
    /// at most `fights::MAX_ARMOUR`): kept by the server and ordered to their game. Refused for
    /// a player not here or dead.
    pub(crate) fn set_player_armour(
        &mut self,
        id: PlayerId,
        armour: f32,
    ) -> Result<Decisions, &'static str> {
        let mut decisions = Decisions::default();
        let seat = self
            .seats
            .get_mut(&id)
            .filter(|seat| seat.left.is_none())
            .ok_or("no such player")?;
        let armour = seat
            .standing
            .set_armour(armour)
            .ok_or("dead (player:Spawn brings them back), or not a number")?;
        decisions.order([id], &armour_order(armour));
        Ok(decisions)
    }

    /// The order that gives player `id`'s game their armour again after a spawn it confirmed.
    /// None for a player not here or with no armour.
    pub(crate) fn spawn_armour(&self, id: PlayerId) -> Option<Order> {
        self.player_armour(id)
            .filter(|armour| *armour > 0.0)
            .map(armour_order)
    }

    /// A death the player's own game reported (its world killed them): ordered to the games
    /// that see them, and told to resources.
    pub(crate) fn reported_death(&self, player: PlayerId, death: Death) -> Decisions {
        let mut decisions = Decisions::default();
        let watchers = self.watchers(player, player);
        died(&mut decisions, player, death, Some(watchers));
        decisions
    }

    /// Take note of a shot before it is judged, hit or miss: its line, who hears it, and what
    /// was looked at of a player's own.
    fn note_shot(
        &mut self,
        player: PlayerId,
        shooter: Option<EntityId>,
        claim: &Claim,
        now: Instant,
    ) -> Option<Fired> {
        self.keep_ray(player, shooter, claim, now);
        let from = shooter.map_or(Subject::Player(player), Subject::Entity);
        let range = self
            .fight_rules
            .loudness(claim.weapon)
            .unwrap_or(loud::SHOT_RANGE);
        self.sight.shots.fired(from, range, now);
        shooter.is_none().then(|| self.fired(player, claim, now))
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

    /// Keep the shot's line with `player`'s seat when it left near who fired it: a blast it set
    /// off is theirs (`crate::world::blasts`).
    fn keep_ray(
        &mut self,
        player: PlayerId,
        shooter: Option<EntityId>,
        claim: &Claim,
        now: Instant,
    ) {
        let from = match shooter {
            None => self.pose(player).map(|pose| pose.position()),
            Some(ped) => self
                .entities
                .get(ped)
                .filter(|entity| entity.simulator == Some(player))
                .map(|entity| entity.position()),
        };
        let near = from.is_some_and(|from| fights::distance(from, claim.origin) <= RAY_ORIGIN);
        if near && let Some(seat) = self.seats.get_mut(&player) {
            seat.standing.rays.push(claim.origin, claim.direction, now);
        }
    }

    /// Whether player `id` is in the fight's world: seated, the current world loaded and, where
    /// the server spawns, spawned. A spectator neither shoots nor is shot.
    fn fighting(&self, id: PlayerId, requires_spawn: bool) -> bool {
        !self.spectating(id)
            && self.seats.get(&id).is_some_and(|seat| {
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
                    let place = pose.map(|pose| pose.position());
                    let mut fighter = Fighter::player(player, &seat.standing, place);
                    fighter.slack = self.origin_slack(player);
                    fighter
                })
            }
        }
    }

    /// Whether the target of a hit, a shared ped (by its entity id) or a player, takes no harm.
    fn invincible(&self, target: u64) -> bool {
        match EntityId::new(target) {
            Some(_) => crate::world::peds::invincible(&self.entities, target),
            None => self.player_invincible(PlayerId::new(target)),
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
            (Some(_), Some(_)) if self.invincible(shot.hit.target) => Err(Refusal::Invincible),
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
                let order = Order::Refused(Refused {
                    target: hit.target,
                    code: refusal.told(),
                });
                decisions.order([claimant], &order);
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
                None => self.hurt_player(claimant, (attacker, weapon), hit, points, decisions)?,
            },
        }
        Ok(())
    }

    /// A hit the referee took on a player: put to the resources before it is dealt
    /// (`World::harm`).
    fn hurt_player(
        &mut self,
        claimant: PlayerId,
        (attacker, weapon): (u64, u32),
        hit: Hit,
        points: f32,
        decisions: &mut Decisions,
    ) -> Result<(), Error> {
        let target = PlayerId::new(hit.target);
        if !self.seats.contains_key(&target) {
            return Err(Error::Key);
        }
        decisions.harms.push(super::harm::hit(
            target,
            claimant,
            (attacker, weapon),
            (points, hit.bone),
        ));
        Ok(())
    }
}

/// The order that sets a player's armour in their game to `armour`, in whole units as the game
/// takes it.
fn armour_order(armour: f32) -> Order {
    Order::Armour(Armour {
        amount: armour.round() as i64,
    })
}
