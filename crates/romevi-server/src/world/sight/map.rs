// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The baked occlusion map in memory (`romevi_session::occlusion` is its file): per 2 m column
//! the bedrock, below which is solid, and per 2 m cell three wall bits, its east, north and top
//! face. Unknown tiles and columns are open. A ray through it is [`super::march`]'s.
use romevi_session::occlusion::{
    Build, CELL, COLUMNS, OcclusionMap, PLANE_WORDS, TILE_COLUMNS, Tile, UNIT,
};

/// The bytes of one word of a bit plane.
const WORD_BYTES: usize = std::mem::size_of::<u64>();
/// The bit planes of a layer: east, north, top.
const PLANES: usize = 3;

/// A face of a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Face {
    East,
    North,
    Top,
}

/// A column: x and y, in cells from the map's origin.
pub(crate) type Column = (i32, i32);

/// The map, ready for rays.
#[derive(Debug)]
pub(crate) struct Map {
    pub(crate) build: Build,
    pub(crate) origin: [f32; 2],
    across: i32,
    down: i32,
    tiles: Vec<Option<Tile>>,
    /// Each tile's highest known bedrock, in metres (`-inf` for a tile with none): a ray above
    /// it in a tile without walls crosses the tile untouched.
    highest: Vec<f32>,
}

impl Map {
    /// The map of `file`.
    pub(crate) fn of(file: OcclusionMap) -> Self {
        let highest = file
            .tiles
            .iter()
            .map(|tile| {
                tile.as_ref()
                    .and_then(Tile::bedrock_range)
                    .map_or(f32::NEG_INFINITY, |(_, high)| f32::from(high) * UNIT)
            })
            .collect();
        Self {
            build: file.build,
            origin: file.origin,
            across: i32::from(file.across),
            down: i32::from(file.down),
            tiles: file.tiles,
            highest,
        }
    }

    /// How many of its tiles are known.
    pub(crate) fn known_tiles(&self) -> usize {
        self.tiles.iter().flatten().count()
    }

    /// About how many bytes it takes.
    pub(crate) fn bytes(&self) -> usize {
        let tile = |tile: &Tile| {
            TILE_COLUMNS * std::mem::size_of::<i16>()
                + tile.layers.len() * PLANES * PLANE_WORDS * WORD_BYTES
        };
        self.tiles.iter().flatten().map(tile).sum()
    }

    /// Tile `(x, y)` (in tiles from the origin), if it is known.
    pub(crate) fn tile(&self, (x, y): (i32, i32)) -> Option<&Tile> {
        if !(0..self.across).contains(&x) || !(0..self.down).contains(&y) {
            return None;
        }
        self.tiles[(y * self.across + x) as usize].as_ref()
    }

    /// Tile `(x, y)`'s highest known bedrock, in metres.
    pub(crate) fn highest(&self, (x, y): (i32, i32)) -> f32 {
        if !(0..self.across).contains(&x) || !(0..self.down).contains(&y) {
            return f32::NEG_INFINITY;
        }
        self.highest[(y * self.across + x) as usize]
    }

    /// The tile a column is in, and its place in that tile.
    fn split((x, y): Column) -> ((i32, i32), usize, usize) {
        let side = COLUMNS as i32;
        (
            (x.div_euclid(side), y.div_euclid(side)),
            x.rem_euclid(side) as usize,
            y.rem_euclid(side) as usize,
        )
    }

    /// Column `column`'s bedrock, in metres; none where it is unknown.
    pub(crate) fn bedrock(&self, column: Column) -> Option<f32> {
        let (tile, x, y) = Self::split(column);
        let unit = *self.tile(tile)?.bedrock.get(y * COLUMNS + x)?;
        (unit != romevi_session::occlusion::UNKNOWN).then(|| f32::from(unit) * UNIT)
    }

    /// Whether `face` of the cell of `column` at `layer` (2 m layers up from 0) blocks.
    pub(crate) fn face(&self, face: Face, column: Column, layer: i32) -> bool {
        let (tile, x, y) = Self::split(column);
        let Some(tile) = self.tile(tile) else {
            return false;
        };
        let Ok(index) = usize::try_from(layer - i32::from(tile.lowest_layer)) else {
            return false;
        };
        let Some(layer) = tile.layers.get(index) else {
            return false;
        };
        let plane = match face {
            Face::East => &layer.east,
            Face::North => &layer.north,
            Face::Top => &layer.top,
        };
        plane.get(y).is_some_and(|row| row >> x & 1 == 1)
    }

    /// The layers tile `tile` has walls in: first and past the last.
    pub(crate) fn layers(&self, tile: (i32, i32)) -> std::ops::Range<i32> {
        self.tile(tile).map_or(0..0, |tile| {
            let lowest = i32::from(tile.lowest_layer);
            lowest..lowest + tile.layers.len() as i32
        })
    }
}

/// The layer a height is in.
pub(crate) fn layer_of(z: f32) -> i32 {
    (z / CELL).floor() as i32
}
