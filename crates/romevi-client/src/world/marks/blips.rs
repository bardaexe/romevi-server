// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The blips the server gave this game, and the game's blips for them.
//!
//! - A blip the server put is made at most [`PER_FRAME`] a frame, with the game's plain
//!   objective style ([`PLAIN`]) or, seen at every zoom, its mission style, then given its icon, its scale, its flashing, its colour and,
//!   last, its label. A put again with the same state changes nothing.
//! - A blip that follows a player or a shared entity is moved from this game's copy of its target
//!   while there is one (once it is [`STEP`] away), and otherwise glides to where the server last
//!   said it is (`blipMove`, [`super::glide`]).
//! - A blip the game lost is made again: a few are looked at each frame.
//! - Out of the world the game shows none (they are made again when it is back); a new session
//!   removes them all.

use std::collections::{BTreeMap, VecDeque};
use std::time::Instant;

use romevi_session::order::marks::Blip;

use super::glide::{Glide, distance};

/// The most blips made in one frame.
pub(crate) const PER_FRAME: usize = 16;
/// The most blips looked at for being lost in one frame.
const CHECKS_PER_FRAME: usize = 32;
/// How far a following blip's target moves before the blip is moved, in metres.
pub(crate) const STEP: f32 = 0.5;
/// The style `BLIP_ADD_FOR_COORDS` and `BLIP_ADD_FOR_RADIUS` make a blip with: a key of the
/// game's blip style table, the hash of `BLIP_STYLE_OBJECTIVE`, the plainest style the in-game
/// probe of the game's styles found (an icon given later is drawn instead of its own).
pub(crate) const PLAIN: u32 = 0x1857_A152;

/// The game's blip natives, as the frame calls them; the tests give a fake.
pub(crate) trait Map {
    /// A new blip at `position` (over `radius` metres when given), its icon on the big map at
    /// every zoom when `every_zoom`; none when the game made none.
    fn add(&mut self, position: [f32; 3], radius: Option<f32>, every_zoom: bool) -> Option<i64>;
    fn sprite(&mut self, blip: i64, sprite: u32);
    fn scale(&mut self, blip: i64, scale: f32);
    fn flashing(&mut self, blip: i64, flashing: bool);
    /// One of the game's named colours, or none for the blip's own.
    fn colour(&mut self, blip: i64, colour: Option<u32>);
    /// Its name on the map.
    fn label(&mut self, blip: i64, words: &str);
    fn place(&mut self, blip: i64, position: [f32; 3]);
    fn exists(&mut self, blip: i64) -> bool;
    fn remove(&mut self, blip: i64);
    /// Where a following blip's target is in this game: from its copy, or the local player.
    fn target(&mut self, player: Option<u64>, entity: Option<u32>) -> Option<[f32; 3]>;
}

/// What the game's blip was given.
#[derive(Clone, Debug, PartialEq)]
struct Applied {
    at: [f32; 3],
    sprite: Option<u32>,
    scale: f32,
    flashing: bool,
    colour: Option<u32>,
    label: Option<String>,
}

/// One blip this game shows.
#[derive(Debug)]
struct Shown {
    resource: String,
    /// As the server last put it.
    state: Blip,
    /// Where the server last said its target is (`blipMove`), since this game had a copy of it.
    told: Option<[f32; 3]>,
    /// Its way to the place told, from the first frame that saw it.
    glide: Option<Glide>,
    /// The game's blip, once made.
    handle: Option<i64>,
    applied: Option<Applied>,
}

impl Shown {
    fn follows(&self) -> bool {
        self.state.player.is_some() || self.state.entity.is_some()
    }

    /// Where the blip is drawn at `now` without a copy of its target: a place the server told
    /// since the last copy starts a glide there; none keeps it where the copy was last. None when
    /// there was neither.
    fn glided(&mut self, now: Instant) -> Option<[f32; 3]> {
        let Some(told) = self.told else {
            return self.glide.map(|glide| glide.at(now));
        };
        let glide = self
            .glide
            .get_or_insert_with(|| Glide::new(self.state.position, now));
        if glide.to() != told {
            glide.told(told, now);
        }
        Some(glide.at(now))
    }
}

/// What this game was given, and the game's blips for it.
#[derive(Debug, Default)]
pub(crate) struct Blips {
    blips: BTreeMap<u32, Shown>,
    /// The game's blips to remove at the next frame.
    doomed: Vec<i64>,
    /// The blips to look at next for being lost.
    checks: VecDeque<u32>,
}

impl Blips {
    pub(crate) fn put(&mut self, resource: &str, state: Blip) {
        match self.blips.get_mut(&state.id) {
            Some(shown) => {
                // A blip over an area and one at a point are different blips of the game, its
                // style is given as it is made, and an icon or a name cannot be taken off: such a
                // change makes the blip again.
                let remake = shown.state.radius != state.radius
                    || shown.state.every_zoom != state.every_zoom
                    || (shown.state.sprite.is_some() && state.sprite.is_none())
                    || (shown.state.label.is_some() && state.label.is_none());
                if remake && let Some(handle) = shown.handle.take() {
                    self.doomed.push(handle);
                    shown.applied = None;
                }
                // A put says where a following blip's target is now.
                let follows = state.player.is_some() || state.entity.is_some();
                shown.told = follows.then_some(state.position);
                if !follows {
                    shown.glide = None;
                }
                shown.state = state;
                resource.clone_into(&mut shown.resource);
            }
            None => {
                self.checks.push_back(state.id);
                let shown = Shown {
                    resource: resource.to_owned(),
                    state,
                    told: None,
                    glide: None,
                    handle: None,
                    applied: None,
                };
                self.blips.insert(shown.state.id, shown);
            }
        }
    }

    /// Where the server says a following blip's target is.
    pub(crate) fn moved(&mut self, id: u32, at: [f32; 3]) {
        if let Some(shown) = self.blips.get_mut(&id)
            && at.iter().all(|v| v.is_finite())
        {
            shown.told = Some(at);
        }
    }

    pub(crate) fn drop_blip(&mut self, id: u32) {
        if let Some(shown) = self.blips.remove(&id)
            && let Some(handle) = shown.handle
        {
            self.doomed.push(handle);
        }
    }

    /// Every blip of `resource` goes, or every blip.
    pub(crate) fn clear(&mut self, resource: Option<&str>) {
        let ids: Vec<u32> = self
            .blips
            .iter()
            .filter(|(_, shown)| resource.is_none_or(|r| r == shown.resource))
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.drop_blip(id);
        }
        if resource.is_none() {
            self.checks.clear();
        }
    }

    /// One frame at `now`: the game's blips brought in line with what this game was given. Out of
    /// the world (`shown` false) the game has none.
    pub(crate) fn frame(&mut self, map: &mut impl Map, shown: bool, now: Instant) {
        for handle in self.doomed.drain(..) {
            map.remove(handle);
        }
        if !shown {
            for blip in self.blips.values_mut() {
                if let Some(handle) = blip.handle.take() {
                    map.remove(handle);
                }
                blip.applied = None;
            }
            return;
        }
        self.look_for_lost(map);
        let mut made = 0;
        for blip in self.blips.values_mut() {
            let followed = if blip.follows() {
                map.target(blip.state.player, blip.state.entity)
            } else {
                None
            };
            // While its copy leads it, a later glide starts from the copy's place, and what the
            // server told before is over.
            if let Some(at) = followed {
                blip.told = None;
                blip.glide = Some(Glide::new(at, now));
            }
            let position = followed
                .or_else(|| blip.glided(now))
                .unwrap_or(blip.state.position);
            // A glide's end is placed exactly, however short its last step.
            let exact = followed.is_none() && blip.glide.is_some_and(|glide| glide.arrived(now));
            if blip.handle.is_none() {
                if made >= PER_FRAME {
                    continue;
                }
                made += 1;
                blip.handle = map.add(position, blip.state.radius, blip.state.every_zoom);
                blip.applied = None;
            }
            if let Some(handle) = blip.handle {
                bring_in_line(map, handle, blip, position, exact);
            }
        }
    }

    /// A few blips are looked at for being lost; a lost one is made again.
    fn look_for_lost(&mut self, map: &mut impl Map) {
        for _ in 0..CHECKS_PER_FRAME.min(self.checks.len()) {
            let Some(id) = self.checks.pop_front() else {
                break;
            };
            let Some(blip) = self.blips.get_mut(&id) else {
                continue;
            };
            self.checks.push_back(id);
            if let Some(handle) = blip.handle
                && !map.exists(handle)
            {
                tracing::debug!("blip {id} of {} was lost; making it again", blip.resource);
                blip.handle = None;
                blip.applied = None;
            }
        }
    }

    /// Whether a blip is given, or one waits to be removed from the game.
    pub(crate) fn held(&self) -> bool {
        !self.blips.is_empty() || !self.doomed.is_empty()
    }

    /// How many blips this game was given, and how many the game has.
    #[cfg(test)]
    pub(crate) fn counts(&self) -> (usize, usize) {
        let made = self.blips.values().filter(|b| b.handle.is_some()).count();
        (self.blips.len(), made)
    }
}

/// The game's blip `handle` given what `blip` should be, at `position` (moved only once it is
/// [`STEP`] away, unless `exact`).
fn bring_in_line(
    map: &mut impl Map,
    handle: i64,
    blip: &mut Shown,
    position: [f32; 3],
    exact: bool,
) {
    // A blip the game just made is at its place, the plain blip's, at the game's own size, in
    // its own colour and with its own name.
    let before = blip.applied.take().unwrap_or(Applied {
        at: position,
        sprite: None,
        scale: 1.0,
        flashing: false,
        colour: None,
        label: None,
    });
    let mut at = before.at;
    if distance(at, position) > STEP || (exact && at != position) {
        map.place(handle, position);
        at = position;
    }
    let state = &blip.state;
    if let Some(wanted) = state.sprite
        && before.sprite != Some(wanted)
    {
        map.sprite(handle, wanted);
    }
    if before.scale != state.scale {
        map.scale(handle, state.scale);
    }
    if before.flashing != state.flashing {
        map.flashing(handle, state.flashing);
    }
    if before.colour != state.colour {
        map.colour(handle, state.colour);
    }
    // Last, so nothing after it can name the blip otherwise.
    if let Some(words) = &state.label
        && before.label.as_ref() != Some(words)
    {
        map.label(handle, words);
    }
    blip.applied = Some(Applied {
        at,
        sprite: state.sprite,
        scale: state.scale,
        flashing: state.flashing,
        colour: state.colour,
        label: state.label.clone(),
    });
}
