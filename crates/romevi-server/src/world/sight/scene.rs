// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The scene: everything a ray is tested against, immutable and shared: the occluder boxes and
//! the baked map ([`Ground`]). The world makes a new one whole when a box changes or a map comes
//! (its [`Scene::epoch`] rises); a view takes the `Arc` under the world's lock and tests its
//! rays after the lock is let go.
use std::collections::BTreeMap;
use std::sync::Arc;

use super::boxes::{Occluder, Occluders};
use super::cells::{Cells, clear_uncached};
use super::map::Map;

/// The side of a tile of the box index, in metres.
pub(crate) const TILE: f32 = 128.0;

/// A tile of the index: x and y, in tiles from the map's origin.
type Tile = (i32, i32);

/// The boxes a ray is tested against, indexed by tile, and the map.
#[derive(Debug, Default)]
pub(crate) struct Scene {
    epoch: u64,
    boxes: Vec<Occluder>,
    /// The boxes each tile touches, by their place in `boxes`.
    tiles: BTreeMap<Tile, Vec<u32>>,
    ground: Ground,
}

/// The baked map, in every bucket (the buckets share the game's world), and the shared cache of
/// its rays round a pair. Both none until a map is loaded.
#[derive(Clone, Debug, Default)]
pub(crate) struct Ground {
    pub(crate) map: Option<Arc<Map>>,
    pub(crate) cells: Option<Arc<Cells>>,
    /// Where the map came from, as the console says it.
    pub(crate) source: String,
}

/// The tile a coordinate pair falls in.
fn tile_of(x: f32, y: f32) -> Tile {
    ((x / TILE).floor() as i32, (y / TILE).floor() as i32)
}

impl Scene {
    /// A scene of `occluders`' boxes, numbered `epoch`, without a map.
    #[cfg(test)]
    pub(crate) fn of(occluders: &Occluders, epoch: u64) -> Self {
        Self::with_ground(occluders, epoch, Ground::default())
    }

    /// A scene of `occluders`' boxes and `ground`, numbered `epoch`.
    pub(crate) fn with_ground(occluders: &Occluders, epoch: u64, ground: Ground) -> Self {
        let boxes: Vec<Occluder> = occluders.all().copied().collect();
        let mut tiles: BTreeMap<Tile, Vec<u32>> = BTreeMap::new();
        for (index, occluder) in boxes.iter().enumerate() {
            let (low, high) = occluder.footprint();
            let (from, to) = (tile_of(low[0], low[1]), tile_of(high[0], high[1]));
            for x in from.0..=to.0 {
                for y in from.1..=to.1 {
                    tiles.entry((x, y)).or_default().push(index as u32);
                }
            }
        }
        Self {
            epoch,
            boxes,
            tiles,
            ground,
        }
    }

    /// Its number: it rises with every change, so a pair judged in another scene is judged
    /// again.
    pub(crate) fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Nothing blocks sight in it.
    pub(crate) fn is_empty(&self) -> bool {
        self.boxes.is_empty() && self.ground.map.is_none()
    }

    /// Whether the boxes or the map block the segment from `from` to `to` in routing bucket
    /// `bucket`.
    pub(crate) fn blocked(&self, bucket: u32, from: [f32; 3], to: [f32; 3]) -> bool {
        self.boxed(bucket, from, to)
            || self
                .ground
                .map
                .as_ref()
                .is_some_and(|map| map.blocked(from, to))
    }

    /// The same for a ray round a pair: the boxes as they are, the map between the points
    /// snapped to their cells, through the cache when there is one.
    pub(crate) fn blocked_around(&self, bucket: u32, from: [f32; 3], to: [f32; 3]) -> bool {
        if self.boxed(bucket, from, to) {
            return true;
        }
        let Some(map) = &self.ground.map else {
            return false;
        };
        match &self.ground.cells {
            Some(cells) => !cells.clear(map, from, to),
            None => !clear_uncached(map, from, to),
        }
    }

    /// How many boxes it has.
    #[cfg(test)]
    pub(crate) fn boxes(&self) -> usize {
        self.boxes.len()
    }

    /// Whether a box blocks the segment from `from` to `to` in routing bucket `bucket`.
    fn boxed(&self, bucket: u32, from: [f32; 3], to: [f32; 3]) -> bool {
        if self.boxes.is_empty() {
            return false;
        }
        let low = tile_of(from[0].min(to[0]), from[1].min(to[1]));
        let high = tile_of(from[0].max(to[0]), from[1].max(to[1]));
        let mut tried: Vec<u32> = Vec::new();
        for x in low.0..=high.0 {
            for y in low.1..=high.1 {
                let Some(indexes) = self.tiles.get(&(x, y)) else {
                    continue;
                };
                for index in indexes {
                    if tried.contains(index) {
                        continue;
                    }
                    tried.push(*index);
                    let occluder = &self.boxes[*index as usize];
                    if occluder.in_bucket(bucket) && occluder.blocks(from, to) {
                        return true;
                    }
                }
            }
        }
        false
    }
}
