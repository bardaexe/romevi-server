// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The markers the server gave this game, and the game's own markers for the nearest of them.
//!
//! The game holds 64 markers of its own, its own among them, so this game draws at most
//! [`MAX_ALIVE`]: the nearest within [`SHOW_WITHIN`] of its player, kept until [`KEEP_WITHIN`]
//! (so one at the edge does not flicker), at most [`PER_FRAME`] made a frame. A marker the game
//! refused is tried again [`RETRY_FRAMES`] frames later. A marker the server changed is made
//! again: the game's markers are not changed once made.

use std::collections::BTreeMap;

use romevi_session::order::marks::Marker;

/// The most of the game's markers this game holds at once.
pub(crate) const MAX_ALIVE: usize = 16;
/// The most made in one frame.
pub(crate) const PER_FRAME: usize = 4;
/// A marker nearer than this to the player is drawn, in metres.
pub(crate) const SHOW_WITHIN: f32 = 75.0;
/// A drawn marker stays until the player is this far, in metres.
pub(crate) const KEEP_WITHIN: f32 = 90.0;
/// How many frames after the game refused a marker it is tried again.
pub(crate) const RETRY_FRAMES: u32 = 60;

/// The game's marker natives, as the frame calls them; the tests give a fake.
pub(crate) trait Draw {
    /// The game's marker for `marker`; none when the game refused.
    fn make(&mut self, marker: &Marker) -> Option<i32>;
    fn remove(&mut self, handle: i32);
}

/// One marker this game was given.
#[derive(Debug)]
struct Given {
    resource: String,
    marker: Marker,
    /// The game's marker, while drawn.
    handle: Option<i32>,
    /// Frames left before a refused one is tried again.
    wait: u32,
}

/// What this game was given, and the game's markers for it.
#[derive(Debug, Default)]
pub(crate) struct Markers {
    given: BTreeMap<u32, Given>,
    doomed: Vec<i32>,
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

impl Markers {
    pub(crate) fn put(&mut self, resource: &str, marker: Marker) {
        let numbers = marker
            .position
            .iter()
            .chain(&marker.rotation)
            .chain([&marker.radius, &marker.height, &marker.alpha])
            .all(|v| v.is_finite());
        if !numbers {
            return;
        }
        if let Some(given) = self.given.get_mut(&marker.id) {
            if given.marker != marker
                && let Some(handle) = given.handle.take()
            {
                self.doomed.push(handle);
            }
            given.marker = marker;
            given.wait = 0;
            resource.clone_into(&mut given.resource);
            return;
        }
        let given = Given {
            resource: resource.to_owned(),
            marker,
            handle: None,
            wait: 0,
        };
        self.given.insert(given.marker.id, given);
    }

    pub(crate) fn drop_marker(&mut self, id: u32) {
        if let Some(handle) = self.given.remove(&id).and_then(|given| given.handle) {
            self.doomed.push(handle);
        }
    }

    /// Every marker of `resource` goes, or every marker.
    pub(crate) fn clear(&mut self, resource: Option<&str>) {
        let ids: Vec<u32> = self
            .given
            .iter()
            .filter(|(_, given)| resource.is_none_or(|r| r == given.resource))
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.drop_marker(id);
        }
    }

    /// One frame: the nearest markers drawn, the far ones taken down. Out of the world (`me`
    /// none) the game draws none.
    pub(crate) fn frame(&mut self, draw: &mut impl Draw, me: Option<[f32; 3]>) {
        for handle in self.doomed.drain(..) {
            draw.remove(handle);
        }
        let Some(me) = me else {
            for given in self.given.values_mut() {
                if let Some(handle) = given.handle.take() {
                    draw.remove(handle);
                }
            }
            return;
        };
        let mut alive = 0;
        for given in self.given.values_mut() {
            let Some(handle) = given.handle else { continue };
            if distance(me, given.marker.position) > KEEP_WITHIN {
                draw.remove(handle);
                given.handle = None;
            } else {
                alive += 1;
            }
        }
        let mut wanted: Vec<(f32, u32)> = self
            .given
            .iter_mut()
            .filter(|(_, given)| given.handle.is_none())
            .filter_map(|(id, given)| {
                given.wait = given.wait.saturating_sub(1);
                let far = distance(me, given.marker.position);
                (far <= SHOW_WITHIN && given.wait == 0).then_some((far, *id))
            })
            .collect();
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
        let room = MAX_ALIVE.saturating_sub(alive).min(PER_FRAME);
        for (_, id) in wanted.into_iter().take(room) {
            let Some(given) = self.given.get_mut(&id) else {
                continue;
            };
            match draw.make(&given.marker) {
                Some(handle) => given.handle = Some(handle),
                None => given.wait = RETRY_FRAMES,
            }
        }
    }

    /// Whether a marker is given, or one waits to be removed from the game.
    pub(crate) fn held(&self) -> bool {
        !self.given.is_empty() || !self.doomed.is_empty()
    }

    /// How many markers this game was given, and how many the game draws.
    #[cfg(test)]
    pub(crate) fn counts(&self) -> (usize, usize) {
        let drawn = self.given.values().filter(|g| g.handle.is_some()).count();
        (self.given.len(), drawn)
    }
}
