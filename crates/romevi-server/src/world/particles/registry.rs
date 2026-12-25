// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The registry: one-shots sent to the games near them, and every looped effect, started,
//! changed and stopped by the resource that owns it, with what each game runs.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use romevi_session::order::particles;
use romevi_session::order::{ParticlePlay, ParticlesPut, ParticlesStop};
use romevi_session::{Order, PlayerId};

use super::kinds::distance;
use super::{
    LEAVE, LookChange, Loop, MAX_LOOPS, MAX_PER_RESOURCE, NewLoop, OneShot, Problem, REACH, View,
};

/// Every looped effect on the server, and what each game runs.
#[derive(Debug, Default)]
pub(crate) struct Particles {
    pub(super) loops: BTreeMap<u32, Loop>,
    /// The last id given: ids are never given twice in a server's run.
    last: u32,
    /// The games whose push stream is open, and the loops each was given.
    pub(super) shown: BTreeMap<PlayerId, BTreeSet<u32>>,
    pub(super) maintained: Option<Instant>,
    /// Orders for the games, in order, until the host takes them.
    pub(super) sends: Vec<(PlayerId, Order)>,
}

/// Whether a player of `bucket` at `at` sees what is at `position` in `only` (none: every
/// bucket); `was` whether their game runs it already.
fn near(
    at: Option<[f32; 3]>,
    bucket: u32,
    position: [f32; 3],
    only: Option<u32>,
    was: bool,
) -> bool {
    let reach = if was { LEAVE } else { REACH };
    only.is_none_or(|only| only == bucket) && at.is_some_and(|at| distance(at, position) <= reach)
}

impl Particles {
    /// The orders to send, in order.
    pub(crate) fn take_sends(&mut self) -> Vec<(PlayerId, Order)> {
        std::mem::take(&mut self.sends)
    }

    /// `resource`'s loop `id`.
    pub(crate) fn loop_of(&self, resource: &str, id: u32) -> Option<&Loop> {
        self.loops
            .get(&id)
            .filter(|found| found.resource == resource)
    }

    /// The ids of `resource`'s loops, in order.
    pub(crate) fn loops_of(&self, resource: &str) -> Vec<u32> {
        self.loops
            .iter()
            .filter(|(_, found)| found.resource == resource)
            .map(|(id, _)| *id)
            .collect()
    }

    /// Play `one` once in the games near it: how many.
    pub(crate) fn play(&mut self, view: &dyn View, one: OneShot) -> Result<usize, Problem> {
        if !one.valid() {
            return Err(Problem::State);
        }
        let order = Order::ParticlePlay(ParticlePlay {
            asset: one.asset,
            name: one.name,
            position: one.position,
            rotation: one.rotation,
            look: one.look,
        });
        let games: Vec<PlayerId> = self
            .shown
            .keys()
            .filter(|player| {
                view.player(**player).is_some_and(|seen| {
                    near(seen.position, seen.bucket, one.position, one.bucket, false)
                })
            })
            .copied()
            .collect();
        for player in &games {
            self.sends.push((*player, order.clone()));
        }
        Ok(games.len())
    }

    /// A new loop of `resource`, given to the games near it: its id.
    pub(crate) fn start(
        &mut self,
        view: &dyn View,
        resource: &str,
        new: NewLoop,
    ) -> Result<u32, Problem> {
        if !new.valid() {
            return Err(Problem::State);
        }
        if new.whereabouts(view).is_none() {
            return Err(Problem::Gone);
        }
        let own = self.loops_of(resource).len();
        if self.loops.len() >= MAX_LOOPS || own >= MAX_PER_RESOURCE {
            return Err(Problem::Limit);
        }
        self.last = self.last.checked_add(1).ok_or(Problem::Limit)?;
        let id = self.last;
        let resource = resource.to_owned();
        self.loops.insert(id, Loop { resource, new });
        self.refresh(view, id);
        Ok(id)
    }

    /// Change how `resource`'s loop `id` is drawn, in every game that runs it.
    pub(crate) fn set(
        &mut self,
        resource: &str,
        id: u32,
        change: LookChange,
    ) -> Result<(), Problem> {
        let found = self
            .loops
            .get_mut(&id)
            .filter(|found| found.resource == resource)
            .ok_or(Problem::Gone)?;
        found.new.look = change.applied(found.new.look).ok_or(Problem::State)?;
        let effect = found.new.wire(id);
        let games: Vec<PlayerId> = self
            .shown
            .iter()
            .filter(|(_, runs)| runs.contains(&id))
            .map(|(player, _)| *player)
            .collect();
        for player in games {
            let put = ParticlesPut {
                effects: vec![effect.clone()],
            };
            self.sends.push((player, Order::ParticlesPut(put)));
        }
        Ok(())
    }

    /// Stop `resource`'s loop `id`, its particles fading out or gone `at_once`; whether it ran.
    pub(crate) fn stop(&mut self, resource: &str, id: u32, at_once: bool) -> bool {
        if self.loop_of(resource, id).is_none() {
            return false;
        }
        self.loops.remove(&id);
        self.forget(&BTreeSet::from([id]), at_once);
        true
    }

    /// Player `player`'s push stream opened: their game runs nothing yet, and is given what is
    /// near them.
    pub(crate) fn ready(&mut self, view: &dyn View, player: PlayerId) {
        self.shown.insert(player, BTreeSet::new());
        self.bring(view, player);
    }

    /// Player `player`'s push stream closed: their game is given nothing more.
    pub(crate) fn unready(&mut self, player: PlayerId) {
        self.shown.remove(&player);
    }

    /// The players whose game is given effects.
    pub(crate) fn ready_ids(&self) -> Vec<PlayerId> {
        self.shown.keys().copied().collect()
    }

    /// The games that run any of `ids` drop them, and are told so.
    pub(super) fn forget(&mut self, ids: &BTreeSet<u32>, at_once: bool) {
        for (player, runs) in &mut self.shown {
            let dropped: Vec<u32> = runs.intersection(ids).copied().collect();
            runs.retain(|id| !ids.contains(id));
            for chunk in dropped.chunks(particles::MAX_IDS) {
                let stop = ParticlesStop {
                    ids: chunk.to_vec(),
                    at_once,
                };
                self.sends.push((*player, Order::ParticlesStop(stop)));
            }
        }
    }

    /// Loop `id` given to the games that came near it, and dropped by those it left.
    fn refresh(&mut self, view: &dyn View, id: u32) {
        let players: Vec<PlayerId> = self.shown.keys().copied().collect();
        for player in players {
            self.bring_only(view, player, Some(id));
        }
    }

    /// `player`'s game given every loop near it, and told to drop those it left.
    pub(super) fn bring(&mut self, view: &dyn View, player: PlayerId) {
        self.bring_only(view, player, None);
    }

    /// As [`Particles::bring`], for loop `only` alone when one is named.
    fn bring_only(&mut self, view: &dyn View, player: PlayerId, only: Option<u32>) {
        let Some(runs) = self.shown.get(&player) else {
            return;
        };
        let seen = view.player(player);
        let (mut put, mut left) = (Vec::new(), Vec::new());
        for (id, found) in &self.loops {
            if only.is_some_and(|only| only != *id) {
                continue;
            }
            let was = runs.contains(id);
            let sees = seen.is_some_and(|seen| {
                found
                    .new
                    .whereabouts(view)
                    .is_some_and(|(position, bucket)| {
                        near(seen.position, seen.bucket, position, bucket, was)
                    })
            });
            match (was, sees) {
                (false, true) => put.push(found.new.wire(*id)),
                (true, false) => left.push(*id),
                _ => {}
            }
        }
        self.tell(player, put, left);
    }

    /// `player`'s game starts `put` and drops `left` at once.
    fn tell(&mut self, player: PlayerId, put: Vec<particles::Looped>, left: Vec<u32>) {
        let Some(runs) = self.shown.get_mut(&player) else {
            return;
        };
        runs.extend(put.iter().map(|effect| effect.id));
        runs.retain(|id| !left.contains(id));
        for chunk in put.chunks(particles::MAX_LOOPS) {
            let order = Order::ParticlesPut(ParticlesPut {
                effects: chunk.to_vec(),
            });
            self.sends.push((player, order));
        }
        for chunk in left.chunks(particles::MAX_IDS) {
            let stop = ParticlesStop {
                ids: chunk.to_vec(),
                at_once: true,
            };
            self.sends.push((player, Order::ParticlesStop(stop)));
        }
    }
}
