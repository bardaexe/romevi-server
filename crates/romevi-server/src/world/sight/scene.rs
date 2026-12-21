// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The scene: everything a ray is tested against, immutable and shared. The world makes a new
//! one whole when a box changes (its [`Scene::epoch`] rises); a view takes the `Arc` under the
//! world's lock and tests its rays after the lock is let go.
use std::collections::BTreeMap;

use super::boxes::{Occluder, Occluders};

/// The side of a tile of the box index, in metres.
pub(crate) const TILE: f32 = 128.0;

/// A tile of the index: x and y, in tiles from the map's origin.
type Tile = (i32, i32);

/// The boxes a ray is tested against, indexed by tile.
#[derive(Debug, Default)]
pub(crate) struct Scene {
    epoch: u64,
    boxes: Vec<Occluder>,
    /// The boxes each tile touches, by their place in `boxes`.
    tiles: BTreeMap<Tile, Vec<u32>>,
}

/// The tile a coordinate pair falls in.
fn tile_of(x: f32, y: f32) -> Tile {
    ((x / TILE).floor() as i32, (y / TILE).floor() as i32)
}

impl Scene {
    /// A scene of `occluders`' boxes, numbered `epoch`.
    pub(crate) fn of(occluders: &Occluders, epoch: u64) -> Self {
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
        }
    }

    /// Its number: it rises with every change, so a pair judged in another scene is judged
    /// again.
    pub(crate) fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Nothing blocks sight in it.
    pub(crate) fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }

    /// How many boxes it has.
    #[cfg(test)]
    pub(crate) fn boxes(&self) -> usize {
        self.boxes.len()
    }

    /// Whether something blocks the segment from `from` to `to` in routing bucket `bucket`.
    pub(crate) fn blocked(&self, bucket: u32, from: [f32; 3], to: [f32; 3]) -> bool {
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
