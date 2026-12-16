// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The grid of cells: what and who is near a place.

use std::collections::{BTreeMap, HashMap};

use romevi_session::PlayerId;

use super::*;

/// A player in the world and where they are.
pub(super) type Placed = (PlayerId, [f32; 3]);

/// The players in the world placed on the grid for one round of [`Registry::maintain`], so that
/// finding those near an entity does not walk every player. Each routing bucket has its own
/// grid: a player is near only what is in their bucket.
pub(super) struct Nearby {
    pub(super) positions: BTreeMap<PlayerId, (u32, [f32; 3])>,
    pub(super) by_cell: HashMap<(u32, i32, i32), Vec<Placed>>,
}

impl Nearby {
    pub(super) fn new(players: &[Presence], routing: &crate::world::routing::Routing) -> Self {
        let positions: BTreeMap<PlayerId, (u32, [f32; 3])> = players
            .iter()
            .filter(|p| p.active)
            .filter_map(|p| Some((p.id, (routing.bucket_of(p.id), p.position?))))
            .collect();
        let mut by_cell: HashMap<(u32, i32, i32), Vec<Placed>> = HashMap::new();
        for (id, (bucket, at)) in &positions {
            let (x, y) = cell(*at);
            by_cell.entry((*bucket, x, y)).or_default().push((*id, *at));
        }
        Self { positions, by_cell }
    }

    /// How far player `id` is from `at` in `bucket`, if they are in the world and that bucket.
    pub(super) fn distance(&self, id: PlayerId, bucket: u32, at: [f32; 3]) -> Option<f32> {
        self.positions
            .get(&id)
            .filter(|(theirs, _)| *theirs == bucket)
            .map(|(_, p)| distance(*p, at))
    }

    /// The players of `bucket` in the cells within `radius` of `at`.
    pub(super) fn around(
        &self,
        bucket: u32,
        at: [f32; 3],
        radius: f32,
    ) -> impl Iterator<Item = &Placed> {
        let (low, high) = (
            cell([at[0] - radius, at[1] - radius, 0.0]),
            cell([at[0] + radius, at[1] + radius, 0.0]),
        );
        (low.0..=high.0)
            .flat_map(move |x| (low.1..=high.1).map(move |y| (bucket, x, y)))
            .filter_map(|key| self.by_cell.get(&key))
            .flatten()
    }

    /// The players of `bucket` within `radius` of `at`, with how far each is.
    pub(super) fn within(&self, bucket: u32, at: [f32; 3], radius: f32) -> Vec<(PlayerId, f32)> {
        self.around(bucket, at, radius)
            .map(|(id, position)| (*id, distance(*position, at)))
            .filter(|(_, d)| *d <= radius)
            .collect()
    }

    /// Whether a player of `bucket` is within `radius` of `at`.
    pub(super) fn any_within(&self, bucket: u32, at: [f32; 3], radius: f32) -> bool {
        self.around(bucket, at, radius)
            .any(|(_, position)| distance(*position, at) <= radius)
    }
}

/// The cell of the grid `position` is in.
pub(crate) fn cell_of(position: [f32; 3]) -> (i32, i32) {
    cell(position)
}

pub(super) fn cell(position: [f32; 3]) -> (i32, i32) {
    (
        (position[0] / CELL).floor() as i32,
        (position[1] / CELL).floor() as i32,
    )
}

/// The straight-line distance between two points.
pub(crate) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let [x, y, z] = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (x * x + y * y + z * z).sqrt()
}

impl Registry {
    /// The entities in `cell`.
    pub(crate) fn in_cell(&self, cell: (i32, i32)) -> impl Iterator<Item = &Entity> {
        self.grid
            .get(&cell)
            .into_iter()
            .flatten()
            .filter_map(|id| self.entities.get(id))
    }

    /// The entities whose cell is within `radius` of `at` (a superset of those within it).
    pub(crate) fn near(&self, at: [f32; 3], radius: f32) -> impl Iterator<Item = &Entity> {
        let (low, high) = (
            cell([at[0] - radius, at[1] - radius, 0.0]),
            cell([at[0] + radius, at[1] + radius, 0.0]),
        );
        (low.0..=high.0)
            .flat_map(move |x| (low.1..=high.1).map(move |y| (x, y)))
            .filter_map(|key| self.grid.get(&key))
            .flatten()
            .filter_map(|id| self.entities.get(id))
    }
}
