// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The map's objects near the player, watched: what turned broken or looted here is reported,
//! and what the server holds is given to the game's own object of that model at that place.
//! Pure, over [`Scene`] (the game, or a test's fake), with the time passed in.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_game::map_objects::Seen;
use romevi_session::map_object::MapObject;

/// How often the objects near the player are looked at.
pub(crate) const LOOK_EVERY: Duration = Duration::from_millis(500);
/// How far around the player objects are watched.
pub(crate) const NEAR: f32 = 25.0;
/// Two places of the same model this close are the same object (as the server has it).
pub(crate) const SAME_PLACE: f32 = 0.12;
/// A state not taken yet is given again after this, at most [`TRIES`] times.
pub(crate) const TRY_EVERY: Duration = Duration::from_secs(2);
pub(crate) const TRIES: u32 = 30;
/// The most states of the server's kept waiting for their object (the nearest), and for how
/// long one whose object is not loaded waits.
pub(crate) const WANTED_KEPT: usize = 512;
pub(crate) const WANTED_FOR: Duration = Duration::from_secs(30 * 60);
/// What this game reported is kept from the server's older orders until the server's answer to
/// the report comes, at most this long (a report the server let go gets no answer).
pub(crate) const ANSWER_WAIT: Duration = Duration::from_secs(10);

/// What the watch asks of the game.
pub(crate) trait Scene {
    /// The objects within [`NEAR`] of the player; none when the game cannot say.
    fn near(&mut self) -> Option<Vec<Seen>>;
    /// The model key of an archetype.
    fn model(&mut self, archetype: u64) -> Option<u64>;
    /// Give `seen` these state bits.
    fn give(&mut self, seen: &Seen, bits: u8);
    /// Put `seen` back whole.
    fn restore(&mut self, seen: &Seen);
}

/// An object seen: its model, its state at the last look, and the place it had when first seen
/// (the place it is named by: a looted stand may fall over).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Known {
    model: u64,
    state: u8,
    place: [f32; 3],
}

/// A state the server holds that is not true here yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Wanted {
    pub(crate) object: MapObject,
    pub(crate) since: Instant,
    pub(crate) tries: u32,
    pub(crate) tried_at: Option<Instant>,
    /// Put back once already (state 0, or the object had bits the server's state lacks).
    pub(crate) restored: bool,
}

/// What the looks did, for the log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    pub(crate) looked: u32,
    pub(crate) reported: u32,
    pub(crate) given: u32,
    pub(crate) already: u32,
    pub(crate) gave_up: u32,
    /// Orders decided before this game's own report, which could only add to it.
    pub(crate) older: u32,
}

/// The watch's state between looks.
#[derive(Default)]
pub(crate) struct Watch {
    seen: BTreeMap<u32, Known>,
    pub(crate) wanted: Vec<Wanted>,
    /// Bits the server asked for, by handle: not news when they show.
    theirs: BTreeMap<u32, u8>,
    /// Bits this game's player gave an object and reported, by handle, and when: an order that
    /// lacks them was decided before the report (the server answers every report it takes with
    /// what it then holds), so it never takes them back.
    ours: BTreeMap<u32, (u8, Instant)>,
    /// What turned broken or looted here, for the server.
    pub(crate) outgoing: Vec<MapObject>,
    pub(crate) counts: Counts,
    looked_at: Option<Instant>,
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

impl Watch {
    /// The server's word on these objects: each replaces what was wanted of the same one.
    pub(crate) fn want(&mut self, objects: &[MapObject], now: Instant) {
        for object in objects {
            self.wanted.retain(|wanted| {
                wanted.object.model != object.model
                    || distance(wanted.object.position, object.position) > SAME_PLACE
            });
            self.wanted.push(Wanted {
                object: *object,
                since: now,
                tries: 0,
                tried_at: None,
                restored: false,
            });
        }
    }

    /// Forget everything: the session ended, or the player is in another bucket.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// The objects near the player that got a state on this server (its word, or the player's own
    /// doing) are put back whole.
    pub(crate) fn give_back(&mut self, scene: &mut impl Scene) {
        if self.theirs.is_empty() && self.ours.is_empty() {
            return;
        }
        for seen in scene.near().unwrap_or_default() {
            if self.theirs.contains_key(&seen.handle) || self.ours.contains_key(&seen.handle) {
                scene.restore(&seen);
            }
        }
    }

    /// Whether anything of a server's is wanted or shown.
    pub(crate) fn holds(&self) -> bool {
        !self.wanted.is_empty() || !self.theirs.is_empty() || !self.ours.is_empty()
    }

    /// One look, when one is due: the player is at `at`. Whether it looked.
    pub(crate) fn look(&mut self, scene: &mut impl Scene, at: [f32; 3], now: Instant) -> bool {
        if self
            .looked_at
            .is_some_and(|then| now.saturating_duration_since(then) < LOOK_EVERY)
        {
            return false;
        }
        self.looked_at = Some(now);
        let Some(near) = scene.near() else {
            return false;
        };
        self.counts.looked = self.counts.looked.saturating_add(near.len() as u32);
        self.remember(scene, &near);
        self.give_wanted(scene, &near, at, now);
        self.report(&near, now);
        self.seen
            .retain(|handle, _| near.iter().any(|seen| seen.handle == *handle));
        self.theirs
            .retain(|handle, _| self.seen.contains_key(handle));
        let seen = &self.seen;
        self.ours.retain(|handle, (_, at)| {
            seen.contains_key(handle) && now.saturating_duration_since(*at) < ANSWER_WAIT
        });
        true
    }

    /// Objects not seen before are remembered as they are: one first seen broken is not news.
    fn remember(&mut self, scene: &mut impl Scene, near: &[Seen]) {
        for seen in near {
            if self.seen.contains_key(&seen.handle) {
                continue;
            }
            if let Some(model) = scene.model(seen.archetype) {
                let known = Known {
                    model,
                    state: seen.state,
                    place: seen.position,
                };
                self.seen.insert(seen.handle, known);
            }
        }
    }

    /// The object of the model within [`SAME_PLACE`] of the place, among those near.
    fn object_of<'a>(&self, near: &'a [Seen], object: &MapObject) -> Option<&'a Seen> {
        near.iter().find(|seen| {
            self.seen.get(&seen.handle).is_some_and(|known| {
                known.model == object.model && distance(known.place, object.position) <= SAME_PLACE
            })
        })
    }

    /// The server's states given to their objects: done when the object shows it, retried,
    /// given up, or waiting for an object that is not loaded.
    fn give_wanted(&mut self, scene: &mut impl Scene, near: &[Seen], at: [f32; 3], now: Instant) {
        self.wanted
            .retain(|wanted| now.saturating_duration_since(wanted.since) < WANTED_FOR);
        if self.wanted.len() > WANTED_KEPT {
            self.wanted.sort_by(|a, b| {
                distance(a.object.position, at).total_cmp(&distance(b.object.position, at))
            });
            self.wanted.truncate(WANTED_KEPT);
        }
        let mut wanted = std::mem::take(&mut self.wanted);
        wanted.retain_mut(|wanted| match self.object_of(near, &wanted.object) {
            Some(seen) => self.give_one(scene, seen, wanted, now),
            None => true,
        });
        self.wanted = wanted;
    }

    /// Give `wanted` to `seen`; whether it is still wanted.
    fn give_one(
        &mut self,
        scene: &mut impl Scene,
        seen: &Seen,
        wanted: &mut Wanted,
        now: Instant,
    ) -> bool {
        let state = wanted.object.state;
        self.theirs.insert(seen.handle, state);
        if let Some(&(ours, _)) = self.ours.get(&seen.handle) {
            if state & ours != ours {
                self.give_older(scene, seen, state);
                return false;
            }
            // The answer to the report (or newer): what follows is the server's word again.
            self.ours.remove(&seen.handle);
        }
        if state == 0 || seen.state & !state != 0 {
            if !wanted.restored {
                scene.restore(seen);
                wanted.restored = true;
                self.counts.given = self.counts.given.saturating_add(1);
            }
            if state == 0 {
                return false;
            }
            if seen.state & !state != 0 {
                return true;
            }
        }
        let lacks = state & !seen.state;
        if lacks == 0 {
            if wanted.tries == 0 {
                self.counts.already = self.counts.already.saturating_add(1);
            }
            return false;
        }
        if wanted
            .tried_at
            .is_some_and(|then| now.saturating_duration_since(then) < TRY_EVERY)
        {
            return true;
        }
        if wanted.tries >= TRIES {
            self.counts.gave_up = self.counts.gave_up.saturating_add(1);
            return false;
        }
        scene.give(seen, lacks);
        wanted.tries += 1;
        wanted.tried_at = Some(now);
        self.counts.given = self.counts.given.saturating_add(1);
        true
    }

    /// An order decided before this game's report on `seen`: what it adds is given, nothing is
    /// taken back (the object is never put back under its player's eyes).
    fn give_older(&mut self, scene: &mut impl Scene, seen: &Seen, state: u8) {
        let lacks = state & !seen.state;
        if lacks != 0 {
            scene.give(seen, lacks);
            self.counts.given = self.counts.given.saturating_add(1);
        }
        self.counts.older = self.counts.older.saturating_add(1);
    }

    /// An object whose state gained a bit since the last look, not one the server asked for:
    /// reported with its model and the place it was first seen at, and kept from older orders.
    fn report(&mut self, near: &[Seen], now: Instant) {
        for seen in near {
            let Some(known) = self.seen.get_mut(&seen.handle) else {
                continue;
            };
            let gained = seen.state & !known.state;
            known.state = seen.state;
            let theirs = self.theirs.get(&seen.handle).copied().unwrap_or(0);
            if gained & !theirs != 0 {
                let before = self.ours.get(&seen.handle).map_or(0, |(bits, _)| *bits);
                self.ours
                    .insert(seen.handle, (before | (gained & !theirs), now));
                self.outgoing.push(MapObject {
                    model: known.model,
                    position: known.place,
                    state: seen.state,
                });
                self.counts.reported = self.counts.reported.saturating_add(1);
            }
        }
    }
}
