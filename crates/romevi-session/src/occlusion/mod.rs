// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The occlusion map's file: what blocks sight in the game's world, as an owner's own game
//! baked it (or the map ROME VI publishes), for the server's check that keeps a game from being
//! sent what its player cannot see. Plain data and its codec: no files are read here.
//!
//! The world is cut into tiles of [`COLUMNS`] by [`COLUMNS`] columns of [`CELL`] metres. Per
//! column the map has its **bedrock**, the lowest surface the bake found (below it is solid),
//! and per cell of a column, layer by layer of [`CELL`] metres up, three **wall bits**: its east
//! face, its north face and its top face, set only when every bake ray across that face was
//! blocked. Unknown tiles and columns are open: on doubt, show.
//!
//! The file: a header ([`MAGIC`], [`FORMAT`], the game build it was baked from, the cell,
//! origin, size in tiles and the bedrock's unit), a table with each tile's place, length and
//! CRC-32 (a length of 0 is an unknown tile), then the tiles: their lowest and highest bedrock,
//! lowest layer and layer count, the bedrock delta-coded then run-length coded, and three bit
//! planes per layer, run-length coded. A decoder that meets anything wrong refuses the whole
//! file.
mod decode;
mod encode;
mod runs;

#[cfg(test)]
mod tests;

pub use decode::decode;
pub use encode::encode;

/// The file's first bytes.
pub const MAGIC: [u8; 4] = *b"RVOC";
/// The format this build writes and reads.
pub const FORMAT: u16 = 1;
/// The side of a cell (a column's width and a layer's height), in metres.
pub const CELL: f32 = 2.0;
/// The columns along a tile's side.
pub const COLUMNS: usize = 64;
/// The columns of a tile.
pub const TILE_COLUMNS: usize = COLUMNS * COLUMNS;
/// The side of a tile, in metres.
pub const TILE: f32 = CELL * COLUMNS as f32;
/// The bedrock's unit, in metres.
pub const UNIT: f32 = 0.25;
/// A column whose bedrock the bake did not find: open.
pub const UNKNOWN: i16 = i16::MIN;
/// The most tiles along either side: 256 tiles of 128 m, about 33 km.
pub const MAX_TILES_ALONG: u16 = 256;
/// The most layers a tile may have: 2 m layers over 2 km.
pub const MAX_LAYERS: u16 = 1024;
/// The words of a bit plane: one row of [`COLUMNS`] bits each.
pub const PLANE_WORDS: usize = COLUMNS;
/// The build of the game a map was baked from: the first bytes of its executable's SHA-256.
pub type Build = [u8; BUILD_BYTES];
/// How many bytes of the executable's SHA-256 name its build.
pub const BUILD_BYTES: usize = 8;

/// The map as a whole.
#[derive(Clone, Debug, PartialEq)]
pub struct OcclusionMap {
    /// The game build it was baked from.
    pub build: Build,
    /// Where tile (0, 0)'s south-west corner is, in metres.
    pub origin: [f32; 2],
    /// Tiles along x (east) and along y (north).
    pub across: u16,
    pub down: u16,
    /// Row by row from the south (y), each from the west (x); none for an unknown tile.
    pub tiles: Vec<Option<Tile>>,
}

/// One tile of [`COLUMNS`] by [`COLUMNS`] columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    /// Each column's bedrock in [`UNIT`]s, row by row from the south ([`UNKNOWN`]: open).
    pub bedrock: Vec<i16>,
    /// The layer the first of `layers` is: layer `n` spans `n * CELL` to `(n + 1) * CELL` up.
    pub lowest_layer: i16,
    /// The wall bits, layer by layer upward.
    pub layers: Vec<Layer>,
}

/// One layer of a tile's cells: three bit planes, one row of [`COLUMNS`] bits a word (bit `x` of
/// word `y` is the cell `x` east, `y` north of the tile's corner).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layer {
    /// The cell's east face blocks.
    pub east: Vec<u64>,
    /// The cell's north face blocks.
    pub north: Vec<u64>,
    /// The cell's top face blocks.
    pub top: Vec<u64>,
}

impl Layer {
    /// A layer with no face set.
    pub fn open() -> Self {
        Self {
            east: vec![0; PLANE_WORDS],
            north: vec![0; PLANE_WORDS],
            top: vec![0; PLANE_WORDS],
        }
    }
}

impl Tile {
    /// A tile of unknown columns and no walls.
    pub fn unknown() -> Self {
        Self {
            bedrock: vec![UNKNOWN; TILE_COLUMNS],
            lowest_layer: 0,
            layers: Vec::new(),
        }
    }

    /// Its lowest and highest known bedrock, in [`UNIT`]s; none when no column is known.
    pub fn bedrock_range(&self) -> Option<(i16, i16)> {
        let known = self.bedrock.iter().copied().filter(|unit| *unit != UNKNOWN);
        known.fold(None, |range, unit| match range {
            None => Some((unit, unit)),
            Some((low, high)) => Some((low.min(unit), high.max(unit))),
        })
    }
}

/// Why a file was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OcclusionError {
    #[error("not an occlusion map")]
    Magic,
    #[error("occlusion map format {0}; this server reads format {FORMAT}")]
    Format(u16),
    #[error("the occlusion map's cell or unit is not this format's")]
    Grid,
    #[error("the occlusion map is too large or its size does not add up")]
    Size,
    #[error("the occlusion map ends early")]
    Truncated,
    #[error("tile {0} of the occlusion map is damaged")]
    Damaged(usize),
}
