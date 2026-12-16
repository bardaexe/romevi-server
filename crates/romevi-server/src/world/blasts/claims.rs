// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game's claims judged against the book and the rules: at most so many a second, places
//! near the claimer, a detonation no farther from its launch than it could fly.
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::blast::{Burning, Explosion, Ignition, Launch, Refusal};

use super::book::{Book, Flight};
use super::{
    CLAIM_REACH, FLIGHT_LIFE, FLIGHT_SLACK, FLIGHTS_PER_PLAYER, LAUNCH_SLACK,
    MAX_CLAIMS_PER_SECOND, MAX_PROJECTILE_SPEED, MIN_FLIGHT_SPEED, TARGET_REACH, distance, finite,
};

impl Book {
    /// A claim from `player`: false past [`MAX_CLAIMS_PER_SECOND`].
    pub(crate) fn claim(&mut self, player: PlayerId, now: Instant) -> bool {
        match self.claims.get_mut(&player) {
            Some((since, count))
                if now.saturating_duration_since(*since) < Duration::from_secs(1) =>
            {
                *count += 1;
                *count <= MAX_CLAIMS_PER_SECOND
            }
            _ => {
                self.claims.insert(player, (now, 1));
                true
            }
        }
    }

    /// Judge an explosion claim from `claimer` (where they are now; none when not in the
    /// world). Taken: the launch it ends, if any (removed from the book).
    pub(crate) fn judge_explosion(
        &mut self,
        claim: &Explosion,
        claimer: PlayerId,
        position: Option<[f32; 3]>,
        now: Instant,
    ) -> Result<Option<(u64, Flight)>, Refusal> {
        let position = position.ok_or(Refusal::Claimer)?;
        if !finite(claim.at) || !claim.scale.is_finite() || claim.scale < 0.0 {
            return Err(Refusal::Place);
        }
        let flight = match claim.projectile {
            Some(launch) => {
                self.expire_flights(now);
                let (&id, flight) = self
                    .flights
                    .iter()
                    .find(|(_, f)| f.owner == claimer && f.launch == launch)
                    .ok_or(Refusal::Projectile)?;
                let elapsed = now.saturating_duration_since(flight.launched).as_secs_f32();
                let speed = distance(flight.velocity, [0.0; 3]).max(MIN_FLIGHT_SPEED);
                if distance(claim.at, flight.at) > speed * (elapsed + 1.0) + FLIGHT_SLACK {
                    return Err(Refusal::Flight);
                }
                Some((id, *flight))
            }
            None => {
                if distance(claim.at, position) > CLAIM_REACH {
                    return Err(Refusal::Place);
                }
                None
            }
        };
        if !self.rules.explosion_allowed(claim.kind) {
            return Err(Refusal::Forbidden);
        }
        if self.rules.forbidden_at(claim.at) {
            return Err(Refusal::Zone);
        }
        if let Some((id, _)) = flight {
            self.flights.remove(&id);
        }
        Ok(flight)
    }

    /// Judge a launch from `claimer` (where they are now; none when not in the world or dead).
    /// Taken: the server's id for it.
    pub(crate) fn judge_launch(
        &mut self,
        claim: &Launch,
        claimer: PlayerId,
        position: Option<[f32; 3]>,
        now: Instant,
    ) -> Result<u64, Refusal> {
        let position = position.ok_or(Refusal::Claimer)?;
        if !finite(claim.at)
            || !finite(claim.velocity)
            || distance(claim.at, position) > LAUNCH_SLACK
            || distance(claim.velocity, [0.0; 3]) > MAX_PROJECTILE_SPEED
        {
            return Err(Refusal::Place);
        }
        if !self.rules.projectile_allowed(claim.weapon) {
            return Err(Refusal::Forbidden);
        }
        if self.rules.forbidden_at(claim.at) {
            return Err(Refusal::Zone);
        }
        self.expire_flights(now);
        let mine: Vec<u64> = self
            .flights
            .iter()
            .filter(|(_, f)| f.owner == claimer)
            .map(|(id, _)| *id)
            .collect();
        if mine.len() >= FLIGHTS_PER_PLAYER
            && let Some(oldest) = mine.first()
        {
            self.flights.remove(oldest);
        }
        // A game that numbers two launches alike keeps only the newer.
        self.flights
            .retain(|_, f| !(f.owner == claimer && f.launch == claim.id));
        self.next_flight = self.next_flight.wrapping_add(1).max(1);
        let id = self.next_flight;
        self.flights.insert(
            id,
            Flight {
                owner: claimer,
                launch: claim.id,
                weapon: claim.weapon,
                at: claim.at,
                velocity: claim.velocity,
                launched: now,
            },
        );
        Ok(id)
    }

    fn expire_flights(&mut self, now: Instant) {
        self.flights
            .retain(|_, f| now.saturating_duration_since(f.launched) < FLIGHT_LIFE);
    }

    /// Judge a fire claim from `claimer` (where they are now; none when not in the world).
    /// `target` is where the player it names is now (none when not in the world).
    pub(crate) fn judge_fire(
        &self,
        claim: &Ignition,
        position: Option<[f32; 3]>,
        target: Option<[f32; 3]>,
    ) -> Result<(), Refusal> {
        let position = position.ok_or(Refusal::Claimer)?;
        if !finite(claim.at) || distance(claim.at, position) > CLAIM_REACH {
            return Err(Refusal::Place);
        }
        if claim.on == Burning::Player {
            let target = target.ok_or(Refusal::Target)?;
            if claim.player.is_none() || distance(claim.at, target) > TARGET_REACH {
                return Err(Refusal::Target);
            }
        }
        if !self.rules.fire_allowed {
            return Err(Refusal::Forbidden);
        }
        if self.rules.forbidden_at(claim.at) {
            return Err(Refusal::Zone);
        }
        Ok(())
    }
}
