// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Occluder boxes: oriented boxes an owner writes in server.toml (`occluder`) or a resource
//! makes (`Occluder.CreateBox`), the ray test against one, and the registry of them all.
use std::collections::BTreeMap;

/// The most boxes server.toml and the console may name, and the most one resource may make.
pub(crate) const MAX_NAMED: usize = 4096;
pub(crate) const MAX_PER_RESOURCE: usize = 4096;
/// The most boxes all resources together may make. Every view's rays are tested against the
/// boxes each tick, so their number has a bound that does not grow with the resources running:
/// four resources at [`MAX_PER_RESOURCE`] use it up.
pub(crate) const MAX_MADE: usize = 4 * MAX_PER_RESOURCE;
/// The largest side a box may have, in metres: a box is a wall or a building, not the map.
pub(crate) const MAX_SIDE: f32 = 2000.0;
/// The longest name a box of server.toml may have, in bytes.
pub(crate) const MAX_NAME: usize = 64;
/// A segment this short (or a box side this thin) is taken as nothing: no division by zero.
const EPSILON: f32 = 1e-6;

/// One occluder box: its centre, its full sides (x, y, z before the heading turns it), its
/// heading in degrees about the up axis, and the routing bucket it stands in (none: every one).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Occluder {
    pub(crate) center: [f32; 3],
    pub(crate) size: [f32; 3],
    pub(crate) heading: f32,
    pub(crate) bucket: Option<u32>,
}

/// Why a box was not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// A number that is not finite, a side not above 0 or above [`MAX_SIDE`].
    Shape,
    /// A name empty or longer than [`MAX_NAME`].
    Name,
    /// The limit of boxes is reached: server.toml's and the console's, or the resource's own.
    Limit,
    /// All resources together have made [`MAX_MADE`] boxes: one goes before another comes.
    Full,
}

impl Occluder {
    /// Whether the box is one: finite numbers and sides above 0 and at most [`MAX_SIDE`].
    pub(crate) fn valid(&self) -> bool {
        self.center.iter().all(|c| c.is_finite())
            && self.heading.is_finite()
            && self
                .size
                .iter()
                .all(|s| s.is_finite() && *s > 0.0 && *s <= MAX_SIDE)
    }

    /// Whether it stands in routing bucket `bucket`.
    pub(crate) fn in_bucket(&self, bucket: u32) -> bool {
        self.bucket.is_none_or(|own| own == bucket)
    }

    /// A point in the box's own frame: from its centre, turned back by its heading.
    fn local(&self, point: [f32; 3]) -> [f32; 3] {
        let (sin, cos) = (-self.heading.to_radians()).sin_cos();
        let [x, y, z] = [
            point[0] - self.center[0],
            point[1] - self.center[1],
            point[2] - self.center[2],
        ];
        [x * cos - y * sin, x * sin + y * cos, z]
    }

    /// Whether a point is inside the box.
    fn contains_local(&self, point: [f32; 3]) -> bool {
        (0..3).all(|axis| point[axis].abs() <= self.size[axis] / 2.0)
    }

    /// Whether the segment from `from` to `to` crosses the box. A segment that starts or ends
    /// inside it is not blocked by it: on doubt, show (a player standing in a box's corner is
    /// not hidden by it).
    pub(crate) fn blocks(&self, from: [f32; 3], to: [f32; 3]) -> bool {
        let (start, end) = (self.local(from), self.local(to));
        if self.contains_local(start) || self.contains_local(end) {
            return false;
        }
        let (mut enter, mut exit) = (0.0_f32, 1.0_f32);
        for axis in 0..3 {
            let half = self.size[axis] / 2.0;
            let delta = end[axis] - start[axis];
            if delta.abs() < EPSILON {
                if start[axis].abs() > half {
                    return false;
                }
                continue;
            }
            let (a, b) = ((-half - start[axis]) / delta, (half - start[axis]) / delta);
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
            if enter > exit {
                return false;
            }
        }
        true
    }

    /// The box's extent on the map, x and y, from its corners: what the tile index takes.
    pub(crate) fn footprint(&self) -> ([f32; 2], [f32; 2]) {
        let (sin, cos) = self.heading.to_radians().sin_cos();
        let (hx, hy) = (self.size[0] / 2.0, self.size[1] / 2.0);
        let reach_x = (hx * cos).abs() + (hy * sin).abs();
        let reach_y = (hx * sin).abs() + (hy * cos).abs();
        (
            [self.center[0] - reach_x, self.center[1] - reach_y],
            [self.center[0] + reach_x, self.center[1] + reach_y],
        )
    }
}

/// Every occluder box: the named ones of server.toml and the console, and each resource's.
#[derive(Clone, Debug, Default)]
pub(crate) struct Occluders {
    named: BTreeMap<String, Occluder>,
    /// Resources' boxes by id: the resource and the box.
    made: BTreeMap<u32, (String, Occluder)>,
    next: u32,
}

impl Occluders {
    /// Box `name` of server.toml or the console, made or replaced.
    pub(crate) fn name(&mut self, name: &str, occluder: Occluder) -> Result<(), Refused> {
        if name.is_empty() || name.len() > MAX_NAME {
            return Err(Refused::Name);
        }
        if !occluder.valid() {
            return Err(Refused::Shape);
        }
        if !self.named.contains_key(name) && self.named.len() >= MAX_NAMED {
            return Err(Refused::Limit);
        }
        self.named.insert(name.to_owned(), occluder);
        Ok(())
    }

    /// Box `name` removed: whether there was one.
    pub(crate) fn unname(&mut self, name: &str) -> bool {
        self.named.remove(name).is_some()
    }

    /// A box of `resource`'s: its id. Refused past [`MAX_PER_RESOURCE`] of its own or past
    /// [`MAX_MADE`] of all resources'; the boxes already made are never taken back for it.
    pub(crate) fn make(&mut self, resource: &str, occluder: Occluder) -> Result<u32, Refused> {
        if !occluder.valid() {
            return Err(Refused::Shape);
        }
        let owned = self.made.values().filter(|(by, _)| by == resource).count();
        if owned >= MAX_PER_RESOURCE {
            return Err(Refused::Limit);
        }
        if self.made.len() >= MAX_MADE {
            return Err(Refused::Full);
        }
        self.next = self.next.wrapping_add(1).max(1);
        while self.made.contains_key(&self.next) {
            self.next = self.next.wrapping_add(1).max(1);
        }
        self.made.insert(self.next, (resource.to_owned(), occluder));
        Ok(self.next)
    }

    /// Box `id`, and the resource it is `resource`'s.
    pub(crate) fn get(&self, resource: &str, id: u32) -> Option<Occluder> {
        self.made
            .get(&id)
            .filter(|(by, _)| by == resource)
            .map(|(_, occluder)| *occluder)
    }

    /// `resource`'s boxes' ids, in order.
    pub(crate) fn ids(&self, resource: &str) -> Vec<u32> {
        self.made
            .iter()
            .filter(|(_, (by, _))| by == resource)
            .map(|(id, _)| *id)
            .collect()
    }

    /// `resource`'s box `id` removed: whether it was there.
    pub(crate) fn remove(&mut self, resource: &str, id: u32) -> bool {
        if self.get(resource, id).is_none() {
            return false;
        }
        self.made.remove(&id).is_some()
    }

    /// `resource` stopped: its boxes go. Whether any went.
    pub(crate) fn stopped(&mut self, resource: &str) -> bool {
        let before = self.made.len();
        self.made.retain(|_, (by, _)| by != resource);
        self.made.len() != before
    }

    /// Every box, the named ones first.
    pub(crate) fn all(&self) -> impl Iterator<Item = &Occluder> {
        self.named
            .values()
            .chain(self.made.values().map(|(_, occluder)| occluder))
    }

    /// How many boxes there are: named, and made by resources.
    pub(crate) fn counts(&self) -> (usize, usize) {
        (self.named.len(), self.made.len())
    }
}
