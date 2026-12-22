// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit b442f07e (its pull
// request 1483): `mods/sixm/src/ped_shape.rs` (`Body`, `Held`, `Worn`, `Want`, `Peds` and their
// tests), with the credits `controls.rs` gives. Changed by the ROME VI contributors, 2026: a
// wish has no owner (the server keeps which resource set it, and sends each player's whole shape),
// so a stop gives nothing back here; whose body is any key; the reading of a ped's own controls
// is left out; the timings and tolerances are named.

//! Holding a shape on a ped: each control the shape names is an offset on the ped's own value,
//! written through the game and written again when the game changes it, until the game rewrites
//! it so often that it is the game's (an animation drives it); what the shape no longer names
//! goes back to the ped's own value, and so does all of it when the wish ends or the player has
//! another ped. The size is held every frame: the game copies its own back whenever it moves the
//! ped.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::controls::{SAME, control_for, same, sane, size_for};

/// Players that have a shape at once.
pub(crate) const MAX_PEDS: usize = 128;
/// How often a ped's controls are looked at. The size is looked at each frame.
pub(crate) const CHECK: Duration = Duration::from_millis(100);
/// Rewritten by the game more than this many times within [`FIGHT_FOR`], a control is the
/// game's (an animation drives it) and is left alone.
pub(crate) const FIGHTS: u32 = 12;
/// The time [`FIGHTS`] are counted over.
pub(crate) const FIGHT_FOR: Duration = Duration::from_secs(3);
/// The game made the ped's controls anew: time for its own values to come in.
pub(crate) const SETTLE: Duration = Duration::from_millis(500);

/// One ped of the game.
pub(crate) trait Body {
    /// Still that ped. Asked before anything below, each time.
    fn alive(&mut self) -> bool;
    /// Where its controls are now, or none while they cannot be read.
    fn store(&mut self) -> Option<usize>;
    fn read(&mut self, id: u32) -> Option<f32>;
    fn write(&mut self, id: u32, value: f32) -> bool;
    fn size(&mut self) -> Option<f32>;
    fn set_size(&mut self, size: f32) -> bool;
}

/// What a player's shape asks: each control's offset, and the size as a factor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Want {
    pub controls: BTreeMap<u32, f32>,
    pub size: Option<f32>,
}

impl Want {
    /// Nothing asked: the ped's own build and size.
    pub fn is_empty(&self) -> bool {
        self.controls.is_empty() && self.size.is_none()
    }
}

/// One control held on a ped.
struct Held {
    id: u32,
    offset: f32,
    /// The game's value before us and the one we wrote last, once read.
    known: Option<(f32, f32)>,
    left_to_game: bool,
    fights: u32,
    since: Option<Instant>,
}

impl Held {
    fn hold(&mut self, body: &mut impl Body, now: Instant) {
        if self.left_to_game {
            return;
        }
        let Some(cur) = body.read(self.id).filter(|v| sane(*v)) else {
            return;
        };
        let (own, ours) = *self.known.get_or_insert((cur, cur));
        let want = control_for(own, self.offset);
        if same(cur, want, SAME) {
            self.known = Some((own, want));
            return;
        }
        // Not what we left there: the game set it.
        if !same(cur, ours, SAME) {
            let since = self
                .since
                .filter(|s| now.saturating_duration_since(*s) <= FIGHT_FOR);
            if since.is_none() {
                self.fights = 0;
                self.since = Some(now);
            }
            self.fights += 1;
            if self.fights > FIGHTS {
                self.left_to_game = true;
                return;
            }
        }
        if body.write(self.id, want) {
            self.known = Some((own, want));
        }
    }

    fn put_back(&self, body: &mut impl Body) {
        let Some((own, ours)) = self.known.filter(|_| !self.left_to_game) else {
            return;
        };
        let cur = body.read(self.id);
        if cur.is_some_and(|c| same(c, ours, SAME) && !same(c, own, SAME)) {
            body.write(self.id, own);
        }
    }
}

/// A ped and what is held on it.
struct Worn<B> {
    ped: u128,
    body: B,
    held: Vec<Held>,
    store: usize,
    settled: Option<Instant>,
    /// When the controls are looked at next.
    next: Option<Instant>,
    /// The ped's own size, once ours is on.
    own_size: Option<f32>,
}

impl<B: Body> Worn<B> {
    fn new(ped: u128, body: B) -> Self {
        Worn {
            ped,
            body,
            held: Vec::new(),
            store: 0,
            settled: None,
            next: None,
            own_size: None,
        }
    }

    /// Holds `want`: what is new is added, what is no longer in it goes back.
    fn step(&mut self, want: &Want, now: Instant) {
        self.step_size(want.size);
        if self.next.is_some_and(|at| now < at) {
            return;
        }
        self.next = Some(now + CHECK);
        let Some(store) = self.body.store() else {
            return;
        };
        for h in std::mem::take(&mut self.held) {
            if want.controls.contains_key(&h.id) {
                self.held.push(h);
            } else {
                h.put_back(&mut self.body);
            }
        }
        for (&id, &offset) in &want.controls {
            match self.held.iter_mut().find(|h| h.id == id) {
                // Another value: the game is asked again.
                Some(h) if h.offset != offset => {
                    h.offset = offset;
                    h.left_to_game = false;
                    h.fights = 0;
                }
                Some(_) => {}
                None => self.held.push(Held {
                    id,
                    offset,
                    known: None,
                    left_to_game: false,
                    fights: 0,
                    since: None,
                }),
            }
        }
        if self.store != store {
            if self.store != 0 {
                self.settled = Some(now + SETTLE);
            }
            self.store = store;
        }
        if let Some(at) = self.settled {
            if now < at {
                return;
            }
            self.settled = None;
            for h in &mut self.held {
                // Our value came along: the own one is still the one we know.
                // Else the game's is read again.
                let cur = self.body.read(h.id);
                h.known = h
                    .known
                    .filter(|(_, ours)| cur.is_some_and(|c| same(c, *ours, SAME)));
                h.left_to_game = false;
                h.fights = 0;
            }
        }
        for h in &mut self.held {
            h.hold(&mut self.body, now);
        }
    }

    fn step_size(&mut self, scale: Option<f32>) {
        match (scale, self.own_size) {
            (None, Some(own)) => {
                if self.body.set_size(own) {
                    self.own_size = None;
                }
            }
            (Some(scale), own) => {
                let Some(own) = own.or_else(|| self.body.size()) else {
                    return;
                };
                if self.body.set_size(size_for(own, scale)) {
                    self.own_size = Some(own);
                }
            }
            (None, None) => {}
        }
    }

    fn put_back(&mut self) {
        if !self.body.alive() {
            return;
        }
        if let Some(own) = self.own_size.take() {
            self.body.set_size(own);
        }
        if !self.held.is_empty() && self.body.store().is_some() {
            for h in std::mem::take(&mut self.held) {
                h.put_back(&mut self.body);
            }
        }
    }
}

/// The shapes wished for each player (by `K`), and the peds they are held on now.
pub(crate) struct Peds<K, B> {
    wants: BTreeMap<K, Want>,
    worn: BTreeMap<K, Worn<B>>,
}

impl<K, B> Peds<K, B> {
    pub(crate) const fn new() -> Self {
        Peds {
            wants: BTreeMap::new(),
            worn: BTreeMap::new(),
        }
    }
}

impl<K: Ord + Copy, B: Body> Peds<K, B> {
    /// Nothing wished and nothing held.
    pub(crate) fn idle(&self) -> bool {
        self.wants.is_empty() && self.worn.is_empty()
    }

    /// Everyone wished for, and everyone a shape is held on.
    pub(crate) fn who(&self) -> Vec<K> {
        let mut all: Vec<K> = self.wants.keys().chain(self.worn.keys()).copied().collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// `who`'s whole shape is `want` now; an empty one gives their ped its own back.
    pub(crate) fn ask(&mut self, who: K, want: Want) -> Result<(), &'static str> {
        if want.is_empty() {
            self.wants.remove(&who);
            return Ok(());
        }
        if !self.wants.contains_key(&who) && self.wants.len() >= MAX_PEDS {
            return Err("too many players");
        }
        // Shown at once when it is another one; the same again costs nothing.
        if self.wants.get(&who) != Some(&want)
            && let Some(w) = self.worn.get_mut(&who)
        {
            w.next = None;
        }
        self.wants.insert(who, want);
        Ok(())
    }

    /// Every wish ends (a new session): the peds get their own back at the next step.
    pub(crate) fn clear(&mut self) {
        self.wants.clear();
    }

    /// `peds`: who has a ped here now, of those in `wants` and `worn`.
    pub(crate) fn step(
        &mut self,
        peds: &BTreeMap<K, u128>,
        now: Instant,
        open: impl Fn(u128) -> Option<B>,
    ) {
        let wants = &self.wants;
        self.worn.retain(|who, w| {
            // Another ped is the player's now, or nothing is wanted: this one gets its own back
            // (it can be there still: our own body, while another is played).
            let stays = wants.contains_key(who) && peds.get(who) == Some(&w.ped) && w.body.alive();
            if !stays {
                w.put_back();
            }
            stays
        });
        for (who, want) in wants {
            let Some(&ped) = peds.get(who) else {
                continue;
            };
            if !self.worn.contains_key(who) {
                let Some(body) = open(ped) else {
                    continue;
                };
                self.worn.insert(*who, Worn::new(ped, body));
            }
            if let Some(w) = self.worn.get_mut(who) {
                w.step(want, now);
            }
        }
    }
}
