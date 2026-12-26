// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Fires a resource keeps burning for a time (`crate::world::blasts::lasting`): started and shown
//! to the games near, lit again in the games that come near later, and put out in the games near
//! when they end (stopped, by their time, or with their resource).
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::order::{FireOut, Order};

use crate::world::blasts::lasting::{Full, LastingFire, Lighting};
use crate::world::blasts::{FIRE_OUT_REACH, FIRE_RANGE, distance};
use crate::world::decisions::Decisions;
use crate::world::roster::Sight;
use crate::world::{Moment, World};

/// A lasting fire as a resource reads it: its id, place, the player blamed and the time left.
pub(crate) type Listed = (u32, [f32; 3], Option<PlayerId>, Duration);

impl<L: Sight> World<L> {
    /// Resource `resource`'s fire at `at`, `owner`'s (blamed, and the bucket it burns in; bucket
    /// 0 without one), burning for `duration`: shown now to the games near, and its id.
    pub(crate) fn start_lasting_fire(
        &mut self,
        resource: &str,
        (at, owner): ([f32; 3], Option<u64>),
        duration: Duration,
        moment: Moment,
    ) -> Result<(u32, Decisions), Full> {
        let owner = owner
            .map(PlayerId::new)
            .filter(|id| self.seats.contains_key(id));
        let bucket = self.blast_bucket(owner);
        let spawn = moment.requires_spawn;
        let told = self.blast_audience(bucket, None, spawn, |place| {
            distance(place, at) <= FIRE_RANGE
        });
        let lighting = Lighting {
            at,
            bucket,
            owner,
            duration,
        };
        let id = self
            .blasts
            .lasting
            .add(resource, lighting, &told, moment.now)?;
        self.blasts.trace(at, bucket, moment.now);
        let mut decisions = Decisions::default();
        self.fire_orders(
            &mut decisions,
            (at, bucket),
            owner,
            None,
            None,
            0,
            (None, 0),
            spawn,
        );
        Ok((id, decisions))
    }

    /// After `player`'s sync, at `place` (none out of the world): the lasting fires whose time is
    /// up end, the players who left are forgotten, and the fires near `player` their game is due
    /// to light again are ordered to it.
    pub(super) fn keep_lasting_fires(
        &mut self,
        decisions: &mut Decisions,
        player: PlayerId,
        place: Option<[f32; 3]>,
        now: Instant,
    ) {
        let World { seats, blasts, .. } = self;
        blasts.lasting.forget(|id| seats.contains_key(&id));
        let ended = self.blasts.lasting.expire(now);
        self.fires_out(&ended, decisions);
        let Some(place) = place else {
            return;
        };
        let bucket = self.blast_bucket(Some(player));
        for (at, owner) in self.blasts.lasting.relight_due(player, bucket, place, now) {
            let order = Order::Fire(romevi_session::order::Fire {
                at,
                owner: owner.map_or(0, PlayerId::get),
                player: 0,
                vehicle: 0,
                weapon: 0,
            });
            decisions.order([player], &order);
        }
    }
}

impl<L> World<L> {
    /// Resource `resource`'s lasting fire `id` ends now, put out in the games near; false when it
    /// has no such fire.
    pub(crate) fn stop_lasting_fire(&mut self, resource: &str, id: u32) -> (bool, Decisions) {
        let mut decisions = Decisions::default();
        let ended: Vec<LastingFire> = self.blasts.lasting.stop(id, resource).into_iter().collect();
        self.fires_out(&ended, &mut decisions);
        (!ended.is_empty(), decisions)
    }

    /// Every lasting fire of bucket `bucket` within `radius` of `at` ends, and whatever burns
    /// there is put out in the games near: how many lasting fires ended.
    pub(crate) fn stop_fires_near(
        &mut self,
        at: [f32; 3],
        radius: f32,
        bucket: u32,
    ) -> (usize, Decisions) {
        let mut decisions = Decisions::default();
        let ended = self.blasts.lasting.stop_near(at, radius, bucket);
        self.fires_out(&ended, &mut decisions);
        let order = Order::FireOut(FireOut { at, radius });
        decisions.order(self.near_fire(bucket, at), &order);
        (ended.len(), decisions)
    }

    /// Resource `resource` stopped: its lasting fires end, put out in the games near.
    pub(crate) fn lasting_fires_stopped(&mut self, resource: &str, decisions: &mut Decisions) {
        let ended = self.blasts.lasting.stopped(resource);
        self.fires_out(&ended, decisions);
    }

    /// Resource `resource`'s lasting fires at `now`, by id.
    pub(crate) fn lasting_fires(&self, resource: &str, now: Instant) -> Vec<Listed> {
        self.blasts
            .lasting
            .of(resource)
            .map(|fire| {
                let left = fire.until.saturating_duration_since(now);
                (fire.id, fire.at, fire.owner, left)
            })
            .collect()
    }

    /// The games near each of `ended` ordered to put it out.
    fn fires_out(&self, ended: &[LastingFire], decisions: &mut Decisions) {
        for fire in ended {
            let order = Order::FireOut(FireOut {
                at: fire.at,
                radius: FIRE_OUT_REACH,
            });
            decisions.order(self.near_fire(fire.bucket, fire.at), &order);
        }
    }

    /// The games in the world of bucket `bucket` within [`FIRE_RANGE`] of `at`, spectators
    /// too: what they are told puts a fire out, which harms no one.
    fn near_fire(&self, bucket: u32, at: [f32; 3]) -> Vec<PlayerId> {
        self.seats
            .iter()
            .filter(|(_, seat)| seat.left.is_none() && seat.loaded == Some(self.world_epoch))
            .map(|(id, _)| *id)
            .filter(|id| self.entities.routing.bucket_of(*id) == bucket)
            .filter(|id| {
                self.pose(*id)
                    .is_some_and(|pose| distance(pose.position(), at) <= FIRE_RANGE)
            })
            .collect()
    }
}
