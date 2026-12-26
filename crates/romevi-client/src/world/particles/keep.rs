// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The effects the server gave this game, and the game's effects for them.
//!
//! - A one-shot waits for its asset to load (asked of the game each frame, never waited on), at
//!   most [`PLAY_WAIT`], then plays once. At most [`MAX_WAITING`] wait; the oldest goes first.
//! - A loop is started once its asset is loaded and, on an entity, once this game has a copy of
//!   it, at most [`STARTS_PER_FRAME`] a frame, then given its look. A put again changes only its
//!   look; one whose entity's copy changed is started again at once, and one the game lost or
//!   did not start after [`START_AGAIN`].
//! - An asset the game loaded for them is let go once nothing used it for [`ASSET_KEPT`], so a game
//!   does not keep every effect it ever showed; one needed again is loaded again. Leaving the
//!   server lets all of them go.
//! - Out of the world the game runs none (they start again when it is back); a new session ends
//!   them all.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use romevi_session::order::ParticlePlay;
use romevi_session::order::particles::{Look, Looped};

/// The most loops started in one frame.
pub(crate) const STARTS_PER_FRAME: usize = 8;
/// How long a one-shot waits for its asset before it is given up.
pub(crate) const PLAY_WAIT: Duration = Duration::from_secs(10);
/// How long after a start the same loop is not started again, when the game made none or lost it:
/// a name the game does not have, or one that is no loop, is not asked for every frame.
pub(crate) const START_AGAIN: Duration = Duration::from_secs(5);
/// How long an asset is kept after the last effect that needed it: longer than what an effect gave
/// off takes to fade, and than the pause between two shots of a repeated one.
pub(crate) const ASSET_KEPT: Duration = Duration::from_secs(60);
/// The most one-shots waiting for their asset.
pub(crate) const MAX_WAITING: usize = 32;

/// The game's particle natives, as the frame calls them; the tests give a fake.
pub(crate) trait Stage {
    /// Whether `asset` is loaded; when it is not, the game is asked to load it.
    fn loaded(&mut self, asset: u32) -> bool;
    /// Lets go of an asset [`Self::loaded`] asked for.
    fn release(&mut self, asset: u32);
    /// Plays a one-shot whose asset is loaded.
    fn play(&mut self, play: &ParticlePlay);
    /// Starts a loop whose asset is loaded, at its place or on the game's entity `on`: its
    /// handle, or none when the game made none.
    fn start(&mut self, effect: &Looped, on: Option<u128>) -> Option<i32>;
    /// Gives a running loop its scale, alpha and tint.
    fn look(&mut self, handle: i32, look: &Look);
    fn exists(&mut self, handle: i32) -> bool;
    /// Ends a loop: its particles fade out, or go `at_once`.
    fn end(&mut self, handle: i32, at_once: bool);
    /// This game's copy of shared entity `id`, if it has one.
    fn entity(&mut self, id: u32) -> Option<u128>;
}

/// One loop this game was given.
#[derive(Debug)]
struct Running {
    want: Looped,
    /// The game's loop, once started, and the entity's copy it was started on.
    handle: Option<i32>,
    on: Option<u128>,
    /// When it was last started, or tried.
    tried: Option<Instant>,
    /// The look it was given.
    applied: Option<Look>,
}

/// What this game was given, and the game's effects for it.
#[derive(Debug, Default)]
pub(crate) struct Effects {
    loops: BTreeMap<u32, Running>,
    /// One-shots waiting for their asset, with when they came.
    waiting: VecDeque<(ParticlePlay, Instant)>,
    /// The game's loops to end at the next frame, and whether at once.
    ending: Vec<(i32, bool)>,
    /// The assets asked of the game, with when an effect last needed each.
    assets: BTreeMap<u32, Instant>,
}

impl Effects {
    /// A one-shot the server sent at `now`.
    pub(crate) fn play(&mut self, play: ParticlePlay, now: Instant) {
        if self.waiting.len() >= MAX_WAITING {
            self.waiting.pop_front();
        }
        self.waiting.push_back((play, now));
    }

    /// A loop to run, or a new look of one that runs.
    pub(crate) fn put(&mut self, effect: Looped) {
        if let Some(running) = self.loops.get_mut(&effect.id) {
            let same = |a: &Looped, b: &Looped| {
                (a.asset, a.name, a.position, a.rotation, a.entity)
                    == (b.asset, b.name, b.position, b.rotation, b.entity)
            };
            if !same(&running.want, &effect)
                && let Some(handle) = running.handle.take()
            {
                self.ending.push((handle, true));
                (running.applied, running.tried) = (None, None);
            }
            running.want = effect;
            return;
        }
        let running = Running {
            want: effect,
            handle: None,
            on: None,
            tried: None,
            applied: None,
        };
        self.loops.insert(running.want.id, running);
    }

    /// The server stopped these loops, or they left this game's reach.
    pub(crate) fn stop(&mut self, ids: &[u32], at_once: bool) {
        for id in ids {
            if let Some(handle) = self.loops.remove(id).and_then(|running| running.handle) {
                self.ending.push((handle, at_once));
            }
        }
    }

    /// Everything goes: a new session.
    pub(crate) fn clear(&mut self) {
        let ids: Vec<u32> = self.loops.keys().copied().collect();
        self.stop(&ids, true);
        self.waiting.clear();
    }

    /// Whether an effect is given, or one waits to be ended in the game.
    pub(crate) fn held(&self) -> bool {
        !self.loops.is_empty()
            || !self.waiting.is_empty()
            || !self.ending.is_empty()
            || !self.assets.is_empty()
    }

    /// Every asset is let go, whatever its time: this game leaves the server.
    pub(crate) fn release_all(&mut self, stage: &mut impl Stage) {
        for (asset, _) in std::mem::take(&mut self.assets) {
            stage.release(asset);
        }
    }

    /// The assets the effects of this frame need are noted at `now`; one no effect needed for
    /// [`ASSET_KEPT`] is let go.
    fn keep_assets(&mut self, stage: &mut impl Stage, now: Instant) {
        let looped = self.loops.values().map(|running| running.want.asset);
        let waiting = self.waiting.iter().map(|(play, _)| play.asset);
        for asset in looped.chain(waiting) {
            self.assets.insert(asset, now);
        }
        self.assets.retain(|asset, needed| {
            let kept = now.saturating_duration_since(*needed) <= ASSET_KEPT;
            if !kept {
                stage.release(*asset);
            }
            kept
        });
    }

    /// One frame at `now`: the game's effects brought in line with what this game was given.
    /// Out of the world (`shown` false) the game runs none, and one-shots are dropped.
    pub(crate) fn frame(&mut self, stage: &mut impl Stage, shown: bool, now: Instant) {
        for (handle, at_once) in self.ending.drain(..) {
            stage.end(handle, at_once);
        }
        self.keep_assets(stage, now);
        if !shown {
            for running in self.loops.values_mut() {
                if let Some(handle) = running.handle.take() {
                    stage.end(handle, true);
                }
                (running.applied, running.tried) = (None, None);
            }
            self.waiting.clear();
            return;
        }
        self.waiting.retain(|(play, since)| {
            if now.saturating_duration_since(*since) > PLAY_WAIT {
                return false;
            }
            if !stage.loaded(play.asset) {
                return true;
            }
            stage.play(play);
            false
        });
        let mut started = 0;
        for running in self.loops.values_mut() {
            lose_gone(stage, running);
            let due = running
                .tried
                .is_none_or(|at| now.saturating_duration_since(at) >= START_AGAIN);
            if running.handle.is_none()
                && due
                && started < STARTS_PER_FRAME
                && begin(stage, running, now)
            {
                started += 1;
            }
            if let Some(handle) = running.handle
                && running.applied != Some(running.want.look)
            {
                stage.look(handle, &running.want.look);
                running.applied = Some(running.want.look);
            }
        }
    }

    /// How many loops this game was given, and how many run in the game.
    #[cfg(test)]
    pub(crate) fn counts(&self) -> (usize, usize) {
        let running = self.loops.values().filter(|r| r.handle.is_some()).count();
        (self.loops.len(), running)
    }
}

/// A loop the game lost, or whose entity's copy is another now, is to start again.
fn lose_gone(stage: &mut impl Stage, running: &mut Running) {
    let Some(handle) = running.handle else {
        return;
    };
    let moved = running
        .want
        .entity
        .is_some_and(|entity| stage.entity(entity) != running.on);
    if moved {
        stage.end(handle, true);
        running.tried = None;
    }
    if moved || !stage.exists(handle) {
        running.handle = None;
        running.applied = None;
    }
}

/// Starts a loop when its asset is loaded and its entity has a copy here: whether it tried.
fn begin(stage: &mut impl Stage, running: &mut Running, now: Instant) -> bool {
    let on = match running.want.entity {
        Some(entity) => match stage.entity(entity) {
            Some(copy) => Some(copy),
            None => return false,
        },
        None => None,
    };
    if !stage.loaded(running.want.asset) {
        return false;
    }
    running.handle = stage.start(&running.want, on);
    running.on = on;
    running.tried = Some(now);
    running.applied = None;
    true
}
