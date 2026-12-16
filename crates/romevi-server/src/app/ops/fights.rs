// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The fight referee's side of the hub (`world::fights` holds the rules and the orders): a
//! game's shot is judged here, and what it decides is sent.
use std::time::Instant;

use romevi_session::entity::EntityId;
use romevi_session::packet::Hit;
use romevi_session::resource::Event;
use romevi_session::{Error, PlayerId};
use serde_json::json;

use crate::app::{Hub, Lobby, Requester};
use crate::world::decisions::Decisions;
use crate::world::fights::{
    self, DAMAGE, Death, Fighter, PLAYER_DAMAGED, REFUSED, Refusal, Shot, died, part,
};

impl Hub {
    /// The hit-rewind window: `hit_rewind_ms` (0 to 1000), 200 when not set.
    pub(crate) fn rewind_window(&self) -> u32 {
        self.convars
            .read()
            .ok()
            .and_then(|convars| convars.get("hit_rewind_ms")?.trim().parse::<u32>().ok())
            .map_or(fights::DEFAULT_REWIND_MS, |ms| {
                ms.min(fights::MAX_REWIND_MS)
            })
    }

    /// A shot from `member`'s game (`fight.shot`): its player's, or (`shooter`) a shared ped's
    /// that game simulates. Judged, and what it decided sent. The target is a player, or a
    /// shared ped by its entity id (`crate::world::peds`).
    pub(crate) fn shot(
        &self,
        member: &Requester,
        seen: u32,
        weapon: u32,
        ray: ([f32; 3], [f32; 3]),
        hit: Option<Hit>,
        shooter: Option<u32>,
    ) -> Result<(), Error> {
        let decisions = self.judge_shot(member, seen, weapon, ray, hit, shooter)?;
        self.send(decisions);
        Ok(())
    }

    /// What [`Hub::shot`] decides, not yet sent: the shot rated, judged, and its hit taken.
    fn judge_shot(
        &self,
        member: &Requester,
        seen: u32,
        weapon: u32,
        (origin, direction): ([f32; 3], [f32; 3]),
        hit: Option<Hit>,
        shooter: Option<u32>,
    ) -> Result<Decisions, Error> {
        let window = self.rewind_window();
        let (now, clock) = (Instant::now(), self.clock());
        let requires_spawn = self.requires_spawn();
        let mut decisions = Decisions::default();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let shooter = match shooter {
                None => None,
                Some(id) => Some(EntityId::new(u64::from(id)).ok_or(Error::BadFrame)?),
            };
            rate_shot(&mut lobby, member, shooter, now)?;
            let Some(hit) = hit else {
                return Ok(decisions);
            };
            let shot = Shot {
                seen,
                weapon,
                origin,
                direction,
                hit,
            };
            let attacker = shooter.map_or(member.id.get(), |ped| u64::from(ped.get()));
            let verdict = {
                let rules = self.rules.lock().unwrap_or_else(|e| e.into_inner());
                verdict(&lobby, member, shooter, &shot, requires_spawn)
                    .and_then(|(by, on)| fights::judge(&shot, clock, window, &by, &on, &rules))
            };
            take_verdict(
                &mut lobby,
                member.id,
                (attacker, weapon),
                hit,
                verdict,
                now,
                &mut decisions,
            )?;
        }
        Ok(decisions)
    }

    /// A resource sets player `id`'s health (`player.Health`) to `health` (the game's units, at
    /// most their maximum), ordered to the games that see them as damage is; at 0 they die,
    /// nobody's kill, and resources hear of it. Refused for a player not here or dead.
    pub(crate) fn set_player_health(&self, id: PlayerId, health: f32) -> Result<(), &'static str> {
        let mut decisions = Decisions::default();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let seat = lobby
                .seats
                .get_mut(&id)
                .filter(|seat| seat.left.is_none())
                .ok_or("no such player")?;
            let (health, killed) = seat
                .standing
                .set(health, Instant::now())
                .ok_or("dead (player:Spawn brings them back), or not a number")?;
            let watchers = watchers(&lobby, id, id);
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
        }
        self.send(decisions);
        Ok(())
    }

    /// A death the player's own game reported (its world killed them): ordered to the games
    /// that see them, and told to resources.
    pub(crate) fn reported_death(&self, player: PlayerId, death: Death) {
        let mut decisions = Decisions::default();
        {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let watchers = watchers(&lobby, player, player);
            died(&mut decisions, player, death, Some(watchers));
        }
        self.send(decisions);
    }
}

/// Who is told about `target`: its own game, `other`'s, and every game that has it in view.
pub(crate) fn watchers(
    lobby: &crate::app::Lobby,
    target: PlayerId,
    other: PlayerId,
) -> Vec<PlayerId> {
    let mut watchers = vec![target, other];
    watchers.extend(
        lobby
            .seats
            .iter()
            .filter(|(_, seat)| {
                seat.viewer
                    .lock()
                    .is_ok_and(|viewer| viewer.shown().contains(&target))
            })
            .map(|(id, _)| *id),
    );
    watchers.sort();
    watchers.dedup();
    watchers
}

/// A game shoots no faster than any weapon can: its player (`member`, holding their seat), and
/// each of its peds (`shooter`).
fn rate_shot(
    lobby: &mut Lobby,
    member: &Requester,
    shooter: Option<EntityId>,
    now: Instant,
) -> Result<(), Error> {
    let Lobby {
        seats, entities, ..
    } = lobby;
    let seat = seats
        .get_mut(&member.id)
        .filter(|seat| seat.connection == member.connection && seat.left.is_none())
        .ok_or(Error::Key)?;
    let rated = match shooter {
        None => seat.standing.shoot(now),
        Some(ped) => entities
            .get_mut(ped)
            .is_none_or(|entity| crate::world::peds::shoot(&mut entity.life, now)),
    };
    if !rated {
        return Err(Error::Rate);
    }
    Ok(())
}

/// Whether player `id` is in the server's world: seated, the current world loaded and, where
/// the server spawns, spawned.
fn in_world(lobby: &Lobby, id: PlayerId, requires_spawn: bool) -> bool {
    lobby.seats.get(&id).is_some_and(|seat| {
        seat.left.is_none()
            && seat.loaded == Some(lobby.world_epoch)
            && (!requires_spawn || seat.spawned)
    })
}

/// One side of a fight in routing bucket `bucket`: a shared ped by its entity id, or a player.
fn fighter(lobby: &Lobby, bucket: u32, id: u64, requires_spawn: bool) -> Option<Fighter<'_>> {
    if lobby.entities.bucket_of(PlayerId::new(id)) != bucket {
        return None;
    }
    match EntityId::new(id) {
        Some(ped) => crate::world::peds::fighter(&lobby.entities, ped),
        None => {
            let player = PlayerId::new(id);
            let pose = lobby
                .pose(player)
                .filter(|_| in_world(lobby, player, requires_spawn));
            lobby.seats.get(&player).map(|seat| {
                Fighter::player(player, &seat.standing, pose.map(|pose| pose.position()))
            })
        }
    }
}

/// Who fights whom in a shot, or why there is no such fight: the shooter (`member`'s player, or
/// a ped their game simulates) and the target, both in the claiming game's routing bucket.
fn verdict<'a>(
    lobby: &'a Lobby,
    member: &Requester,
    shooter: Option<EntityId>,
    shot: &Shot,
    requires_spawn: bool,
) -> Result<(Fighter<'a>, Fighter<'a>), Refusal> {
    let attacker = shooter.map_or(member.id.get(), |ped| u64::from(ped.get()));
    // A fight is within one routing bucket: the claiming game's.
    let bucket = lobby.entities.routing.bucket_of(member.id);
    // A ped's shot is its simulating game's to claim.
    let simulates = shooter.is_none_or(|ped| {
        lobby.entities.get(ped).is_some_and(|entity| {
            entity.kind == romevi_session::entity::Kind::Ped && entity.simulator == Some(member.id)
        })
    });
    let by = fighter(lobby, bucket, attacker, requires_spawn).filter(|_| simulates);
    match (by, fighter(lobby, bucket, shot.hit.target, requires_spawn)) {
        (None, _) => Err(Refusal::Shooter),
        (_, None) => Err(Refusal::Target),
        (Some(_), Some(_)) if crate::world::peds::invincible(&lobby.entities, shot.hit.target) => {
            Err(Refusal::Invincible)
        }
        (Some(by), Some(on)) => Ok((by, on)),
    }
}

/// What a judged shot does: refused, the shooter's game is told why; taken, the target (a
/// shared ped or a player) is hurt.
fn take_verdict(
    lobby: &mut Lobby,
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
            Some(ped) => crate::app::ops::peds::hurt(
                lobby,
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
            None => hurt_player(
                lobby,
                claimant,
                (attacker, weapon),
                hit,
                points,
                now,
                decisions,
            )?,
        },
    }
    Ok(())
}

/// A hit the referee took on a player: their health lowered, the games that see them ordered,
/// resources told, and the death if it killed.
fn hurt_player(
    lobby: &mut Lobby,
    claimant: PlayerId,
    (attacker, weapon): (u64, u32),
    hit: Hit,
    points: f32,
    now: Instant,
    decisions: &mut Decisions,
) -> Result<(), Error> {
    let target = PlayerId::new(hit.target);
    let seat = lobby.seats.get_mut(&target).ok_or(Error::Key)?;
    let (_, max) = seat.standing.health();
    let amount = points / 100.0 * max;
    let (health, killed) = seat
        .standing
        .harm(amount, Some(PlayerId::new(attacker)), weapon, now);
    let watchers = watchers(lobby, target, claimant);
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

#[cfg(test)]
mod tests;
