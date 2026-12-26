// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The fires resources keep burning for a time of their choosing (`World.StartFire` with a
//! duration): each with its id, its resource and when each game was last ordered to show it.
//! A game that comes within [`FIRE_RANGE`] is ordered to light it, and again every
//! [`RELIGHT_EVERY`] while it stays near, so a fire the game let burn out burns again; the
//! server's word is what lasts.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::PlayerId;

use super::{
    FIRE_OUT_REACH, FIRE_RANGE, MAX_LASTING_FIRES, MAX_LASTING_FIRES_PER_RESOURCE,
    MIN_FIRE_OUT_RADIUS, RELIGHT_EVERY, distance,
};

/// A fire a resource keeps burning.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LastingFire {
    /// Its id, 1 and up, as the resource is given it.
    pub id: u32,
    pub at: [f32; 3],
    /// Its routing bucket.
    pub bucket: u32,
    /// The player blamed for what it burns.
    pub owner: Option<PlayerId>,
    /// The resource that started it.
    pub resource: String,
    /// When it goes out.
    pub until: Instant,
    /// When each game was last ordered to show it.
    lit: BTreeMap<PlayerId, Instant>,
}

/// Why a lasting fire was not started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Full {
    /// The server keeps [`MAX_LASTING_FIRES`] already.
    Server,
    /// The resource keeps [`MAX_LASTING_FIRES_PER_RESOURCE`] already.
    Resource,
}

/// A fire to start: where, of which bucket, whose, for how long.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lighting {
    pub at: [f32; 3],
    pub bucket: u32,
    pub owner: Option<PlayerId>,
    pub duration: Duration,
}

/// Every lasting fire, by id.
#[derive(Debug, Default)]
pub(crate) struct Lasting {
    fires: BTreeMap<u32, LastingFire>,
    /// The last id given.
    last_id: u32,
}

impl Lasting {
    pub(crate) fn is_empty(&self) -> bool {
        self.fires.is_empty()
    }

    /// Start `resource`'s fire, told to `told` now: its id, or which limit it would pass.
    pub(crate) fn add(
        &mut self,
        resource: &str,
        lighting: Lighting,
        told: &[PlayerId],
        now: Instant,
    ) -> Result<u32, Full> {
        if self.fires.len() >= MAX_LASTING_FIRES {
            return Err(Full::Server);
        }
        if self.of(resource).count() >= MAX_LASTING_FIRES_PER_RESOURCE {
            return Err(Full::Resource);
        }
        let id = self.next_id();
        let lit = told.iter().map(|player| (*player, now)).collect();
        self.fires.insert(
            id,
            LastingFire {
                id,
                at: lighting.at,
                bucket: lighting.bucket,
                owner: lighting.owner,
                resource: resource.to_owned(),
                until: now + lighting.duration,
                lit,
            },
        );
        Ok(id)
    }

    /// The next free id: 1 and up, never 0, none in use.
    fn next_id(&mut self) -> u32 {
        loop {
            self.last_id = self.last_id.checked_add(1).unwrap_or(1);
            if !self.fires.contains_key(&self.last_id) {
                return self.last_id;
            }
        }
    }

    /// `resource`'s fire `id` ended now; none when it has no such fire.
    pub(crate) fn stop(&mut self, id: u32, resource: &str) -> Option<LastingFire> {
        let theirs = self.fires.get(&id)?.resource == resource;
        theirs.then(|| self.fires.remove(&id)).flatten()
    }

    /// Every fire of bucket `bucket` within `radius` of `at` ended now, of any resource.
    pub(crate) fn stop_near(&mut self, at: [f32; 3], radius: f32, bucket: u32) -> Vec<LastingFire> {
        self.take(|fire| fire.bucket == bucket && distance(fire.at, at) <= radius)
    }

    /// `resource` stopped: its fires end.
    pub(crate) fn stopped(&mut self, resource: &str) -> Vec<LastingFire> {
        self.take(|fire| fire.resource == resource)
    }

    /// The fires whose time is up at `now` end.
    pub(crate) fn expire(&mut self, now: Instant) -> Vec<LastingFire> {
        self.take(|fire| fire.until <= now)
    }

    fn take(&mut self, ends: impl Fn(&LastingFire) -> bool) -> Vec<LastingFire> {
        let ended: Vec<u32> = self
            .fires
            .values()
            .filter(|fire| ends(fire))
            .map(|fire| fire.id)
            .collect();
        ended
            .into_iter()
            .filter_map(|id| self.fires.remove(&id))
            .collect()
    }

    /// `resource`'s fires, by id.
    pub(crate) fn of<'a>(&'a self, resource: &'a str) -> impl Iterator<Item = &'a LastingFire> {
        self.fires
            .values()
            .filter(move |fire| fire.resource == resource)
    }

    /// The fires `player`'s game, at `place` in bucket `bucket`, is to be ordered to light now:
    /// those near it it was never ordered to show, or not for [`RELIGHT_EVERY`]. Each is
    /// counted as ordered.
    pub(crate) fn relight_due(
        &mut self,
        player: PlayerId,
        bucket: u32,
        place: [f32; 3],
        now: Instant,
    ) -> Vec<([f32; 3], Option<PlayerId>)> {
        let mut due = Vec::new();
        for fire in self.fires.values_mut() {
            if fire.bucket != bucket {
                continue;
            }
            if distance(fire.at, place) > FIRE_RANGE {
                // Their game lets it go meanwhile: back, they are shown it at once.
                fire.lit.remove(&player);
                continue;
            }
            let fresh = fire
                .lit
                .get(&player)
                .is_some_and(|last| now.saturating_duration_since(*last) < RELIGHT_EVERY);
            if !fresh {
                fire.lit.insert(player, now);
                due.push((fire.at, fire.owner));
            }
        }
        due
    }

    /// The fire of bucket `bucket` whose flames `near` says reach a player, the newest first:
    /// who is blamed.
    pub(crate) fn reaching(
        &self,
        bucket: u32,
        near: impl Fn([f32; 3]) -> bool,
    ) -> Option<Option<PlayerId>> {
        self.fires
            .values()
            .rev()
            .find(|fire| fire.bucket == bucket && near(fire.at))
            .map(|fire| fire.owner)
    }

    /// The fires of bucket `bucket` within `radius` of `at` are ordered to every game near again.
    pub(crate) fn light_again(&mut self, at: [f32; 3], radius: f32, bucket: u32) {
        for fire in self.fires.values_mut() {
            if fire.bucket == bucket && distance(fire.at, at) <= radius {
                fire.lit.clear();
            }
        }
    }

    /// How far round `at` a fire that ended there is put out: [`FIRE_OUT_REACH`], or half the way to
    /// the nearest fire of the bucket that goes on. None when one burns at the same place.
    pub(crate) fn reach_of_an_end(&self, at: [f32; 3], bucket: u32) -> Option<f32> {
        let others = self.fires.values().filter(|fire| fire.bucket == bucket);
        let reach = others.fold(FIRE_OUT_REACH, |reach, fire| {
            reach.min(distance(fire.at, at) / 2.0)
        });
        (reach >= MIN_FIRE_OUT_RADIUS).then_some(reach)
    }

    /// Forget what was ordered to the games of the players `present` says are gone (they left,
    /// or went to another bucket): back, they are ordered each fire again.
    pub(crate) fn forget(&mut self, present: impl Fn(PlayerId) -> bool) {
        for fire in self.fires.values_mut() {
            fire.lit.retain(|player, _| present(*player));
        }
    }

    /// The games each fire was ordered to, for tests.
    #[cfg(test)]
    pub(crate) fn told(&self, id: u32) -> Vec<PlayerId> {
        self.fires
            .get(&id)
            .map(|fire| fire.lit.keys().copied().collect())
            .unwrap_or_default()
    }
}
