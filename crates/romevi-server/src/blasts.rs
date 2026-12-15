// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Explosions, projectiles and fire: the server decides (phase 3 of
//! `docs/design/SERVER-AUTHORITY.md`). This module holds the rules and the server's book; the
//! claims, orders and events are in [`orders`].
//!
//! - **Explosions.** The game where something explodes (a grenade, a rocket, a vehicle, the
//!   world, a legacy client script) claims it (`blast.explosion`). The server takes it with basic
//!   sanity checks and the resources' rules, orders every other game within
//!   [`EXPLOSION_RANGE`] to show it, and computes the damage to each player from their distance
//!   to it ([`kinds`]), judged where they were when the claimer saw it (the hit-rewind window).
//!   Walls do not count. The damage goes out as phase 1's `romevi:damage` orders.
//! - **Projectiles.** The launch is claimed (`blast.projectile`: weapon, place, velocity); the
//!   games near its path are told and fly a copy. The thrower's game flies the real one, and its
//!   detonation is an explosion claim naming the launch: the server's point is where it went off
//!   in every game.
//! - **Fire.** A fire a game started is claimed (`blast.fire`); the server orders it to the
//!   games in range, and each game spreads its own. The server keeps each fire for
//!   [`FIRE_LIFE`]: a player who comes within [`FIRE_REACH`] catches fire, and a burning player
//!   loses [`BURN_PER_SECOND`] for [`BURN`], ordered as damage like any other. A game also says
//!   when its player starts and stops burning (`blast.burning`), which covers fire that spread
//!   there and the server never saw: they burn while it lasts.
//! - **Hooks.** A game says whether its hooks are on (`game.hooks`). Without them it cannot
//!   withhold its own fire damage to its player, so the server takes none of its burn damage
//!   from them (explosions it shows without hooks do no damage there, so theirs stays).
//! - **Shared vehicles.** A claim may name one; only the game that simulates it may, and an
//!   explosion of one wrecks it (`romevi:vehicleDestroyed`). Its health is its game's.
//! - **Rules** ([`Rules`]): explosion types, projectile weapons and fire allowed or not, each
//!   type's damage and radius, and zones where none of them is taken. Phase 1's safe zones
//!   protect the players in them from all of it, and friendly fire off spares teammates.
//!
//! Everything here is within one routing bucket (`crate::buckets`): a claim's, its claimer's; a
//! resource's explosion or fire, its owner's (bucket 0 without one). Only the games of that
//! bucket are ordered, hurt or set alight, and a player who changes bucket stops burning.
//!
//! Basic sanity only, as for hits: places are finite and near the claimer, a detonation is no
//! farther from its launch than the projectile could fly, at most [`MAX_CLAIMS_PER_SECOND`]
//! claims a second (past it, `ERROR rate`).

pub(crate) mod kinds;
mod orders;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use romevi_script::Blast;
use romevi_session::PlayerId;
use romevi_session::blast::{Burning, Explosion, Ignition, Launch, Refusal};

pub(crate) use kinds::Kind;

/// Claims a game may make in a second, all kinds together.
pub(crate) const MAX_CLAIMS_PER_SECOND: u32 = 20;
/// A claimed explosion or fire is this near its claimer (no weapon reaches farther).
pub(crate) const CLAIM_REACH: f32 = crate::fights::MAX_RANGE;
/// A launch leaves this near its claimer (the player may be in a fast vehicle).
pub(crate) const LAUNCH_SLACK: f32 = 25.0;
/// No projectile flies faster, in metres a second.
pub(crate) const MAX_PROJECTILE_SPEED: f32 = 500.0;
/// The speed a detonation's distance from its launch is judged by, at least: a grenade bounces
/// and a rocket speeds up after it leaves.
const MIN_FLIGHT_SPEED: f32 = 60.0;
/// Metres a detonation may be beyond the farthest the projectile could have flown.
const FLIGHT_SLACK: f32 = 30.0;
/// How long a launch waits for its detonation.
pub(crate) const FLIGHT_LIFE: Duration = Duration::from_secs(30);
/// Launches in flight a player may have; the oldest goes first.
const FLIGHTS_PER_PLAYER: usize = 32;
/// Games this near an explosion are ordered to show it.
pub(crate) const EXPLOSION_RANGE: f32 = 400.0;
/// Games this near a projectile's path (its first seconds) are told of its launch.
pub(crate) const PROJECTILE_RANGE: f32 = 300.0;
/// The seconds of a projectile's path that count for [`PROJECTILE_RANGE`].
const PATH_SECONDS: f32 = 5.0;
/// Games this near a fire are ordered to show it.
pub(crate) const FIRE_RANGE: f32 = 250.0;
/// A player this near a fire (on the ground) catches it...
pub(crate) const FIRE_REACH: f32 = 3.5;
/// ...and this near in height.
const FIRE_HEIGHT: f32 = 3.0;
/// How long the server keeps a fire.
pub(crate) const FIRE_LIFE: Duration = Duration::from_secs(20);
/// Fires the server keeps; the oldest goes first.
const MAX_FIRES: usize = 64;
/// How long a player burns.
pub(crate) const BURN: Duration = Duration::from_secs(6);
/// What burning takes, in points of a 100-point bar a second.
pub(crate) const BURN_PER_SECOND: f32 = 12.0;
/// Burn damage is ordered in steps of at least this many points (and when the burn ends).
pub(crate) const BURN_STEP: f32 = 5.0;
/// The longest gap between two of a player's syncs that burns them (a game that stops syncing
/// does not take the time it was away at once).
const BURN_GAP: Duration = Duration::from_millis(500);
/// A fire claimed on a player is this near them.
pub(crate) const TARGET_REACH: f32 = 6.0;
/// The largest scale a claim is taken at.
const MAX_CLAIM_SCALE: f32 = 1.0;

pub(crate) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn finite(v: [f32; 3]) -> bool {
    v.iter().all(|c| c.is_finite())
}

/// How far `point` is from the path a projectile takes in its first [`PATH_SECONDS`].
pub(crate) fn path_distance(point: [f32; 3], from: [f32; 3], velocity: [f32; 3]) -> f32 {
    let path: [f32; 3] = std::array::from_fn(|i| velocity[i] * PATH_SECONDS);
    let length2: f32 = path.iter().map(|c| c * c).sum();
    if !length2.is_finite() || length2 < 1e-6 {
        return distance(point, from);
    }
    let along: f32 = (0..3).map(|i| (point[i] - from[i]) * path[i]).sum::<f32>() / length2;
    let t = along.clamp(0.0, 1.0);
    distance(point, std::array::from_fn(|i| from[i] + path[i] * t))
}

/// A zone where no explosion, launch or fire is taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Zone {
    pub center: [f32; 3],
    /// Metres, measured on the ground.
    pub radius: f32,
}

/// What a blast rule is about, for its owner.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Owned {
    /// Every explosion type's setting.
    Explosions,
    Explosion(u32),
    Damage(u32),
    /// Every projectile's setting.
    Projectiles,
    Projectile(u32),
    Fire,
    Zone(String),
}

/// What resources set for explosions, projectiles and fire.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rules {
    /// Every explosion type, unless [`Rules::explosions`] says otherwise for one.
    pub explosions_allowed: bool,
    pub explosions: BTreeMap<u32, bool>,
    /// A type's damage and radius in place of the table's.
    pub damage: BTreeMap<u32, (f32, Option<f32>)>,
    pub projectiles_allowed: bool,
    pub projectiles: BTreeMap<u32, bool>,
    pub fire_allowed: bool,
    pub zones: BTreeMap<String, Zone>,
    /// The resource that set each; its rules go when it stops.
    owners: crate::fights::Owners<Owned>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            explosions_allowed: true,
            explosions: BTreeMap::new(),
            damage: BTreeMap::new(),
            projectiles_allowed: true,
            projectiles: BTreeMap::new(),
            fire_allowed: true,
            zones: BTreeMap::new(),
            owners: crate::fights::Owners::default(),
        }
    }
}

impl Rules {
    /// Take resource `owner`'s rule. Orders ([`Blast::Explode`], [`Blast::Ignite`]) are not
    /// rules and change nothing here.
    pub(crate) fn change(&mut self, owner: &str, blast: &Blast) {
        match blast {
            Blast::ExplosionAllowed { kind, allowed } => match kind {
                Some(kind) => {
                    self.explosions.insert(*kind, *allowed);
                    self.owners.mark(Owned::Explosion(*kind), owner, true);
                }
                None => {
                    self.explosions.clear();
                    self.owners
                        .retain(|key| !matches!(key, Owned::Explosion(_)));
                    self.explosions_allowed = *allowed;
                    self.owners.mark(Owned::Explosions, owner, !*allowed);
                }
            },
            Blast::ExplosionDamage {
                kind,
                damage,
                radius,
            } => match damage {
                Some(damage) if damage.is_finite() => {
                    let radius = radius.filter(|r| r.is_finite() && *r > 0.0);
                    self.damage.insert(
                        *kind,
                        (damage.clamp(0.0, 1000.0), radius.map(|r| r.min(100.0))),
                    );
                    self.owners.mark(Owned::Damage(*kind), owner, true);
                }
                _ => {
                    self.damage.remove(kind);
                    self.owners.mark(Owned::Damage(*kind), owner, false);
                }
            },
            Blast::ProjectileAllowed { weapon, allowed } => match weapon {
                Some(weapon) => {
                    self.projectiles.insert(*weapon, *allowed);
                    self.owners.mark(Owned::Projectile(*weapon), owner, true);
                }
                None => {
                    self.projectiles.clear();
                    self.owners
                        .retain(|key| !matches!(key, Owned::Projectile(_)));
                    self.projectiles_allowed = *allowed;
                    self.owners.mark(Owned::Projectiles, owner, !*allowed);
                }
            },
            Blast::FireAllowed { allowed } => {
                self.fire_allowed = *allowed;
                self.owners.mark(Owned::Fire, owner, !*allowed);
            }
            Blast::Zone {
                name,
                center,
                radius,
            } => match radius {
                Some(radius) if radius.is_finite() && *radius > 0.0 && finite(*center) => {
                    self.zones.insert(
                        name.clone(),
                        Zone {
                            center: *center,
                            radius: *radius,
                        },
                    );
                    self.owners.mark(Owned::Zone(name.clone()), owner, true);
                }
                _ => {
                    self.zones.remove(name);
                    self.owners.mark(Owned::Zone(name.clone()), owner, false);
                }
            },
            Blast::Explode { .. } | Blast::Ignite { .. } => {}
        }
    }

    /// Resource `owner` stopped: the rules it set go back to the defaults.
    pub(crate) fn stopped(&mut self, owner: &str) {
        for key in self.owners.take(owner) {
            match key {
                Owned::Explosions => self.explosions_allowed = true,
                Owned::Explosion(kind) => {
                    self.explosions.remove(&kind);
                }
                Owned::Damage(kind) => {
                    self.damage.remove(&kind);
                }
                Owned::Projectiles => self.projectiles_allowed = true,
                Owned::Projectile(weapon) => {
                    self.projectiles.remove(&weapon);
                }
                Owned::Fire => self.fire_allowed = true,
                Owned::Zone(name) => {
                    self.zones.remove(&name);
                }
            }
        }
    }

    pub(crate) fn explosion_allowed(&self, kind: u32) -> bool {
        self.explosions
            .get(&kind)
            .copied()
            .unwrap_or(self.explosions_allowed)
    }

    pub(crate) fn projectile_allowed(&self, weapon: u32) -> bool {
        self.projectiles
            .get(&weapon)
            .copied()
            .unwrap_or(self.projectiles_allowed)
    }

    /// Inside a zone where nothing of this is taken.
    pub(crate) fn forbidden_at(&self, at: [f32; 3]) -> bool {
        self.zones
            .values()
            .any(|zone| (at[0] - zone.center[0]).hypot(at[1] - zone.center[1]) <= zone.radius)
    }

    /// What an explosion type does, with the resources' damage.
    pub(crate) fn kind(&self, kind: u32) -> Kind {
        let table = kinds::of(kind);
        match self.damage.get(&kind) {
            Some((damage, radius)) => table.with(*damage, *radius),
            None => table,
        }
    }
}

/// A launch the server took, waiting for its detonation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Flight {
    pub owner: PlayerId,
    /// The thrower's game's number for it.
    pub launch: u32,
    pub weapon: u32,
    pub at: [f32; 3],
    pub velocity: [f32; 3],
    pub launched: Instant,
}

/// A fire the server keeps for its damage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fire {
    pub at: [f32; 3],
    /// Its routing bucket.
    pub bucket: u32,
    pub owner: Option<PlayerId>,
    pub weapon: u32,
    pub until: Instant,
}

/// A burning player.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Burn {
    owner: Option<PlayerId>,
    weapon: u32,
    until: Instant,
    last: Instant,
    /// Points taken but not yet ordered.
    owed: f32,
}

/// What a player's fire did since their last sync.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Exposure {
    /// They caught fire now (from a fire they came near): who lit it.
    pub caught: Option<(Option<PlayerId>, u32)>,
    /// Points to take now, who is blamed, with what.
    pub damage: Option<(f32, Option<PlayerId>, u32)>,
}

/// What the server keeps of explosions, projectiles and fire.
#[derive(Debug, Default)]
pub(crate) struct Book {
    pub rules: Rules,
    flights: BTreeMap<u64, Flight>,
    next_flight: u64,
    fires: VecDeque<Fire>,
    burns: BTreeMap<PlayerId, Burn>,
    /// The players whose games say they are burning.
    aflame: BTreeSet<PlayerId>,
    /// The players whose games say their hooks are on.
    hooked: BTreeSet<PlayerId>,
    /// Claims in the current second: when it started, and how many.
    claims: BTreeMap<PlayerId, (Instant, u32)>,
}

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

    /// No fire is kept and no one burns: a sync has nothing to do here.
    pub(crate) fn quiet(&self) -> bool {
        self.fires.is_empty() && self.burns.is_empty() && self.aflame.is_empty()
    }

    /// Forget the players who left (`present` is false for them): their launches, burns,
    /// claims and what their games said.
    pub(crate) fn prune(&mut self, present: impl Fn(PlayerId) -> bool) {
        self.flights.retain(|_, flight| present(flight.owner));
        self.burns.retain(|player, _| present(*player));
        self.aflame.retain(|player| present(*player));
        self.hooked.retain(|player| present(*player));
        self.claims.retain(|player, _| present(*player));
    }

    /// `player` went to another routing bucket: their launches and their burn are the old one's.
    pub(crate) fn moved(&mut self, player: PlayerId) {
        self.flights.retain(|_, flight| flight.owner != player);
        self.burns.remove(&player);
        self.aflame.remove(&player);
    }

    /// What `player`'s game says of its hooks.
    pub(crate) fn set_hooks(&mut self, player: PlayerId, on: bool) {
        if on {
            self.hooked.insert(player);
        } else {
            self.hooked.remove(&player);
        }
    }

    /// Whether `player`'s game said its hooks are on (until it says, they are taken as off).
    pub(crate) fn hooks_on(&self, player: PlayerId) -> bool {
        self.hooked.contains(&player)
    }

    /// `player`'s game says they started (`burning`) or stopped burning. While they burn by
    /// its word their burn goes on ([`Book::exposure`]); a burn of the server's own runs its
    /// time whatever the game says. True when this starts a burn the server did not have.
    pub(crate) fn report_burning(&mut self, player: PlayerId, burning: bool, now: Instant) -> bool {
        if !burning {
            self.aflame.remove(&player);
            return false;
        }
        self.aflame.insert(player);
        match self.burns.get_mut(&player) {
            Some(burn) if burn.until > now => false,
            Some(burn) => {
                burn.until = now;
                false
            }
            None => {
                self.burns.insert(
                    player,
                    Burn {
                        owner: None,
                        weapon: 0,
                        until: now,
                        last: now,
                        owed: 0.0,
                    },
                );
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

    /// Keep a fire at `at` of bucket 0 for its damage.
    #[cfg(test)]
    pub(crate) fn add_fire(
        &mut self,
        at: [f32; 3],
        owner: Option<PlayerId>,
        weapon: u32,
        now: Instant,
    ) {
        self.add_fire_in(at, 0, owner, weapon, now);
    }

    /// Keep a fire at `at` of routing bucket `bucket` for its damage.
    pub(crate) fn add_fire_in(
        &mut self,
        at: [f32; 3],
        bucket: u32,
        owner: Option<PlayerId>,
        weapon: u32,
        now: Instant,
    ) {
        self.fires.retain(|fire| fire.until > now);
        if self.fires.len() >= MAX_FIRES {
            self.fires.pop_front();
        }
        self.fires.push_back(Fire {
            at,
            bucket,
            owner,
            weapon,
            until: now + FIRE_LIFE,
        });
    }

    /// Set `player` alight; false when they were burning already (the burn goes on as it was).
    pub(crate) fn ignite(
        &mut self,
        player: PlayerId,
        owner: Option<PlayerId>,
        weapon: u32,
        now: Instant,
    ) -> bool {
        if self.burns.get(&player).is_some_and(|burn| burn.until > now) {
            return false;
        }
        let owed = self.burns.get(&player).map_or(0.0, |burn| burn.owed);
        self.burns.insert(
            player,
            Burn {
                owner,
                weapon,
                until: now + BURN,
                last: now,
                owed,
            },
        );
        true
    }

    /// [`Book::exposure_in`] in bucket 0.
    #[cfg(test)]
    pub(crate) fn exposure(
        &mut self,
        player: PlayerId,
        position: Option<[f32; 3]>,
        now: Instant,
    ) -> Exposure {
        self.exposure_in(player, 0, position, now)
    }

    /// What fire did to `player`, in routing bucket `bucket`, since their last sync.
    /// `position`: where they are, none when they are not in the world or dead (a dead player
    /// stops burning). Only the bucket's fires set them alight.
    pub(crate) fn exposure_in(
        &mut self,
        player: PlayerId,
        bucket: u32,
        position: Option<[f32; 3]>,
        now: Instant,
    ) -> Exposure {
        self.fires.retain(|fire| fire.until > now);
        let Some(position) = position else {
            self.burns.remove(&player);
            self.aflame.remove(&player);
            return Exposure::default();
        };
        let mut exposure = Exposure::default();
        let burning = self.burns.get(&player).is_some_and(|burn| burn.until > now);
        if !burning
            && let Some(fire) = self.fires.iter().rev().find(|fire| {
                fire.bucket == bucket
                    && (position[0] - fire.at[0]).hypot(position[1] - fire.at[1]) <= FIRE_REACH
                    && (position[2] - fire.at[2]).abs() <= FIRE_HEIGHT
            })
        {
            let (owner, weapon) = (fire.owner, fire.weapon);
            self.ignite(player, owner, weapon, now);
            exposure.caught = Some((owner, weapon));
        }
        // Burning by their game's word: the burn lasts until now at least, and goes on.
        let reported = self.aflame.contains(&player);
        if reported {
            let burn = self.burns.entry(player).or_insert(Burn {
                owner: None,
                weapon: 0,
                until: now,
                last: now,
                owed: 0.0,
            });
            burn.until = burn.until.max(now);
        }
        let Some(burn) = self.burns.get_mut(&player) else {
            return exposure;
        };
        let end = now.min(burn.until);
        let elapsed = end.saturating_duration_since(burn.last).min(BURN_GAP);
        burn.last = end;
        burn.owed += BURN_PER_SECOND * elapsed.as_secs_f32();
        let over = now >= burn.until && !reported;
        if burn.owed >= BURN_STEP || (over && burn.owed > 0.0) {
            exposure.damage = Some((burn.owed, burn.owner, burn.weapon));
            burn.owed = 0.0;
        }
        if over {
            self.burns.remove(&player);
        }
        exposure
    }

    /// The launches waiting, for tests.
    #[cfg(test)]
    pub(crate) fn flights(&self) -> usize {
        self.flights.len()
    }
}
