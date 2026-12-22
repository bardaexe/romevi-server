// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The hides this game keeps, and putting one right: pure, behind [`Scenery`].

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// How near the player a hide is kept in the game, in metres.
pub(super) const HIDE_RANGE: f32 = 500.0;
/// How often a kept model hide is made again, for parts that streamed in since.
pub(super) const REFRESH: Duration = Duration::from_secs(2);
/// The most hides looked at in one frame: a round of the most hides takes 64 frames.
const HIDES_A_FRAME: usize = 16;
/// The most hides kept, as the server keeps them.
pub(super) const MAX_HIDES: usize = 1024;
/// Centimetres in a metre: places are kept to whole centimetres.
const CENTIMETRES: f32 = 100.0;

/// What this game does to hide its scenery.
pub(super) trait Scenery {
    /// A loose object hidden, with what it had before.
    type Hidden;
    /// Make the model hide of `model` at `at`.
    fn hide_model(&self, model: u64, at: [f32; 3]);
    /// Take that model hide back.
    fn unhide_model(&self, model: u64, at: [f32; 3]);
    /// Hide the loose object of `model` at `at`, when there is one.
    fn hide_object(&self, model: u64, at: [f32; 3]) -> Option<Self::Hidden>;
    /// Whether `hidden` is still the object of `model` at `at`.
    fn still(&self, model: u64, at: [f32; 3], hidden: &Self::Hidden) -> bool;
    /// Give the loose object back as it was.
    fn restore(&self, hidden: &Self::Hidden);
}

/// A kept hide.
#[derive(Debug)]
pub(super) struct Hide<H> {
    /// What the server wants: false once given back.
    pub(super) hidden: bool,
    /// When its model hide was last made, while it is in the game.
    pub(super) made: Option<Instant>,
    /// The loose object hidden there.
    pub(super) object: Option<H>,
}

/// A scenery object: its model's key and its place in whole centimetres.
pub(super) type Key = (u64, [i32; 3]);

/// The kept hides, and the hide the next frame starts at.
#[derive(Debug)]
pub(super) struct Kept<H> {
    pub(super) hides: BTreeMap<Key, Hide<H>>,
    next: Key,
}

impl<H> Kept<H> {
    pub(super) const fn new() -> Self {
        Self {
            hides: BTreeMap::new(),
            next: (0, [i32::MIN; 3]),
        }
    }

    /// The server's word on the object of `model` at `at`.
    pub(super) fn order(&mut self, model: u64, at: [f32; 3], hidden: bool) {
        let Some(key) = spot(at).map(|at| (model, at)) else {
            return;
        };
        if let Some(hide) = self.hides.get_mut(&key) {
            hide.hidden = hidden;
        } else if hidden && self.hides.len() < MAX_HIDES {
            let (made, object) = (None, None);
            self.hides.insert(
                key,
                Hide {
                    hidden,
                    made,
                    object,
                },
            );
        }
    }

    /// Every hide goes.
    pub(super) fn give_back_all(&mut self) {
        for hide in self.hides.values_mut() {
            hide.hidden = false;
        }
    }

    /// The next [`HIDES_A_FRAME`] hides put right, for a player at `me`.
    pub(super) fn step<G: Scenery<Hidden = H>>(
        &mut self,
        game: &G,
        me: Option<[f32; 3]>,
        now: Instant,
    ) {
        let keys: Vec<Key> = self
            .hides
            .range(self.next..)
            .chain(self.hides.range(..self.next))
            .map(|(key, _)| *key)
            .take(HIDES_A_FRAME)
            .collect();
        for key in keys {
            self.next = after(key);
            let keep = self
                .hides
                .get_mut(&key)
                .is_some_and(|hide| settle(game, key, hide, me, now));
            if !keep {
                self.hides.remove(&key);
            }
        }
    }
}

/// The key just after `key`, where the next frame starts.
fn after((model, at): Key) -> Key {
    match at[2].checked_add(1) {
        Some(z) => (model, [at[0], at[1], z]),
        None => (model.wrapping_add(1), [i32::MIN; 3]),
    }
}

/// A place to whole centimetres; none for a place that is not one.
fn spot(at: [f32; 3]) -> Option<[i32; 3]> {
    at.iter()
        .all(|metres| metres.is_finite())
        .then(|| at.map(|metres| (metres * CENTIMETRES).round() as i32))
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

/// Put one hide right in the game; whether it is still to be kept.
fn settle<G: Scenery>(
    game: &G,
    (model, place): Key,
    hide: &mut Hide<G::Hidden>,
    me: Option<[f32; 3]>,
    now: Instant,
) -> bool {
    let at = place.map(|centimetres| centimetres as f32 / CENTIMETRES);
    let near = me.is_some_and(|me| distance(me, at) <= HIDE_RANGE);
    if !hide.hidden || !near {
        if hide.made.take().is_some() {
            game.unhide_model(model, at);
        }
        if !hide.hidden
            && let Some(object) = hide.object.take().filter(|o| game.still(model, at, o))
        {
            game.restore(&object);
        }
        return hide.hidden;
    }
    if hide
        .made
        .is_some_and(|made| now.saturating_duration_since(made) < REFRESH)
    {
        return true;
    }
    if hide.made.is_some() {
        game.unhide_model(model, at);
    }
    game.hide_model(model, at);
    hide.made = Some(now);
    if !hide
        .object
        .as_ref()
        .is_some_and(|o| game.still(model, at, o))
    {
        hide.object = game.hide_object(model, at);
    }
    true
}
