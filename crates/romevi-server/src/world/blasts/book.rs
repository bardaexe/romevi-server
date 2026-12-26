// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server keeps of explosions, projectiles and fire: launches in flight, fires and
//! burning players.
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Instant;

use romevi_session::PlayerId;

use super::causes::Traces;
use super::lasting::Lasting;
use super::{
    BURN, BURN_GAP, BURN_PER_SECOND, BURN_STEP, FIRE_HEIGHT, FIRE_LIFE, FIRE_REACH, MAX_FIRES,
    Rules, distance,
};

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
    pub(super) flights: BTreeMap<u64, Flight>,
    pub(super) next_flight: u64,
    fires: VecDeque<Fire>,
    burns: BTreeMap<PlayerId, Burn>,
    /// The players whose games say they are burning.
    aflame: BTreeSet<PlayerId>,
    /// The players whose games say their hooks are on.
    hooked: BTreeSet<PlayerId>,
    /// Claims in the current second: when it started, and how many.
    pub(super) claims: BTreeMap<PlayerId, (Instant, u32)>,
    /// Explosions and fires claimed in the current minute, the same way.
    pub(super) minutes: BTreeMap<PlayerId, (Instant, u32)>,
    /// The latest blasts the server took.
    pub(super) traces: Traces,
    /// The fires resources keep burning for a time of their own.
    pub(crate) lasting: Lasting,
}

impl Book {
    /// No fire is kept and no one burns: a sync has nothing to do here.
    pub(crate) fn quiet(&self) -> bool {
        self.fires.is_empty()
            && self.burns.is_empty()
            && self.aflame.is_empty()
            && self.lasting.is_empty()
    }

    /// Forget the players who left (`present` is false for them): their launches, burns,
    /// claims, what their games said and which lasting fires they were shown.
    pub(crate) fn prune(&mut self, present: impl Fn(PlayerId) -> bool) {
        self.lasting.forget(&present);
        self.flights.retain(|_, flight| present(flight.owner));
        self.burns.retain(|player, _| present(*player));
        self.aflame.retain(|player| present(*player));
        self.hooked.retain(|player| present(*player));
        self.claims.retain(|player, _| present(*player));
        self.minutes.retain(|player, _| present(*player));
    }

    /// `player` went to another routing bucket: their launches, their burn and the lasting fires
    /// they were shown are the old one's.
    pub(crate) fn moved(&mut self, player: PlayerId) {
        self.lasting.forget(|other| other != player);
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

    /// What burns within `radius` of `at` in bucket `bucket` was put out: it sets nobody alight any
    /// more. The lasting fires are ended by themselves.
    pub(crate) fn put_out(&mut self, at: [f32; 3], radius: f32, bucket: u32) {
        self.fires
            .retain(|fire| fire.bucket != bucket || distance(fire.at, at) > radius);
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
        if !burning && let Some((owner, weapon)) = self.reaching(bucket, position) {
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

    /// The fire of bucket `bucket` whose flames reach a player at `position`, the newest first,
    /// a lasting one before the others: who is blamed, and with what.
    fn reaching(&self, bucket: u32, position: [f32; 3]) -> Option<(Option<PlayerId>, u32)> {
        let near = |at: [f32; 3]| {
            (position[0] - at[0]).hypot(position[1] - at[1]) <= FIRE_REACH
                && (position[2] - at[2]).abs() <= FIRE_HEIGHT
        };
        let lasting = self.lasting.reaching(bucket, near).map(|owner| (owner, 0));
        lasting.or_else(|| {
            self.fires
                .iter()
                .rev()
                .find(|fire| fire.bucket == bucket && near(fire.at))
                .map(|fire| (fire.owner, fire.weapon))
        })
    }

    /// The launches waiting, for tests.
    #[cfg(test)]
    pub(crate) fn flights(&self) -> usize {
        self.flights.len()
    }
}
