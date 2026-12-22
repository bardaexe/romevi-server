// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One tile of the occlusion map baked from rays, a row of columns a step: plain code over a
//! [`Probe`], so it is tested with a made-up world and runs in the game with the game's rays
//! (`super::probe`).
//!
//! 1. **Bedrock**: per column a ray down from the sky; after each hit, again from just below
//!    it, until nothing is hit. The first hit is the column's top, the last its bedrock.
//! 2. **Walls**: only for the faces between columns where something stands (a top more than
//!    [`STANDS`] over the bedrock, in either): per face and layer, 16 points
//!    [`FACE_STEP`] apart, a ray from one cell's middle to the other's through each, both ways.
//!    The face is set only when every ray was blocked; the first clear one leaves it open.
//! 3. **Floors** (top faces): only in columns whose top is more than [`FLOORED`] over the
//!    bedrock, the same way upward and downward.
//!
//! A hit on a see-through surface goes on behind it. On doubt, open.
use romevi_session::occlusion::{
    CELL, COLUMNS, Layer, PLANE_WORDS, TILE_COLUMNS, Tile, UNIT, UNKNOWN,
};

/// Where the down rays start, metres up: above anything the game's world has.
pub(crate) const SKY: f32 = 1500.0;
/// Where they end, metres up: below its deepest ground.
pub(crate) const DEPTH: f32 = -200.0;
/// How far below a hit the next down ray starts, in metres.
pub(crate) const BELOW_HIT: f32 = 0.05;
/// The most surfaces one column's walk takes before it stops (its last is the bedrock).
pub(crate) const MAX_SURFACES: usize = 64;
/// How far behind a see-through surface a ray goes on from, in metres.
pub(crate) const PAST_SEE_THROUGH: f32 = 0.05;
/// The most see-through surfaces one ray passes before it counts as open.
pub(crate) const MAX_SEE_THROUGH: usize = 8;
/// Something stands in a column whose top is this far over its bedrock, in metres.
pub(crate) const STANDS: f32 = 1.0;
/// Floors are looked for in columns whose top is this far over their bedrock, in metres.
pub(crate) const FLOORED: f32 = 2.5;
/// The points across a face: 4 by 4, this far apart, the first half a step in.
pub(crate) const FACE_STEP: f32 = 0.5;
const FACE_POINTS: usize = 4;

/// What a ray met first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hit {
    pub(crate) at: [f32; 3],
    /// Glass, a fence and the like: sight goes through.
    pub(crate) see_through: bool,
}

/// The rays a bake is made of.
pub(crate) trait Probe {
    /// The first surface the segment from `from` to `to` meets; none when it meets nothing.
    fn first_hit(&mut self, from: [f32; 3], to: [f32; 3]) -> Option<Hit>;
}

/// Whether the segment is blocked, see-through surfaces passed.
pub(crate) fn blocked(probe: &mut impl Probe, from: [f32; 3], to: [f32; 3]) -> bool {
    let mut start = from;
    for _ in 0..MAX_SEE_THROUGH {
        match probe.first_hit(start, to) {
            None => return false,
            Some(hit) if !hit.see_through => return true,
            Some(hit) => start = toward(hit.at, to, PAST_SEE_THROUGH),
        }
    }
    false
}

fn toward(from: [f32; 3], to: [f32; 3], by: f32) -> [f32; 3] {
    let along = [0, 1, 2].map(|axis| to[axis] - from[axis]);
    let length = along.iter().map(|c| c * c).sum::<f32>().sqrt();
    if length <= by {
        return to;
    }
    [0, 1, 2].map(|axis| from[axis] + along[axis] / length * by)
}

/// A column's top and bedrock, in metres; none where nothing was hit.
type Surfaces = Option<(f32, f32)>;

/// Which part of the bake is under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Bedrock,
    Walls,
    Floors,
}

/// One tile's bake: [`TileBake::step`] does one row of columns of the current stage.
pub(crate) struct TileBake {
    corner: [f32; 2],
    stage: Stage,
    row: usize,
    columns: Vec<Surfaces>,
    lowest_layer: i32,
    layers: Vec<Layer>,
}

impl TileBake {
    /// The bake of the tile whose south-west corner is `corner` (world metres).
    pub(crate) fn new(corner: [f32; 2]) -> Self {
        Self {
            corner,
            stage: Stage::Bedrock,
            row: 0,
            columns: Vec::with_capacity(TILE_COLUMNS),
            lowest_layer: 0,
            layers: Vec::new(),
        }
    }

    /// One row of the bake; the tile once it is done.
    pub(crate) fn step(&mut self, probe: &mut impl Probe) -> Option<Tile> {
        match self.stage {
            Stage::Bedrock => {
                for x in 0..COLUMNS {
                    let surfaces = surfaces(probe, self.middle(x, self.row));
                    self.columns.push(surfaces);
                }
            }
            Stage::Walls => {
                for x in 0..COLUMNS {
                    self.walls(probe, x, self.row);
                }
            }
            Stage::Floors => {
                for x in 0..COLUMNS {
                    self.floors(probe, x, self.row);
                }
            }
        }
        self.row += 1;
        if self.row < COLUMNS {
            return None;
        }
        self.row = 0;
        match self.stage {
            Stage::Bedrock => {
                self.make_layers();
                self.stage = Stage::Walls;
                None
            }
            Stage::Walls => {
                self.stage = Stage::Floors;
                None
            }
            Stage::Floors => Some(self.tile()),
        }
    }

    /// The middle of column `(x, y)`, in world metres.
    fn middle(&self, x: usize, y: usize) -> [f32; 2] {
        const MIDDLE: f32 = 0.5;
        [
            self.corner[0] + (x as f32 + MIDDLE) * CELL,
            self.corner[1] + (y as f32 + MIDDLE) * CELL,
        ]
    }

    fn surfaces_at(&self, x: usize, y: usize) -> Surfaces {
        self.columns.get(y * COLUMNS + x).copied().flatten()
    }

    /// The layers the tile's walls and floors may be in: from its lowest bedrock to its highest
    /// top where something stands.
    fn make_layers(&mut self) {
        let standing = self
            .columns
            .iter()
            .flatten()
            .filter(|(top, bedrock)| top - bedrock > STANDS);
        let (low, high) = standing.fold(
            (f32::INFINITY, f32::NEG_INFINITY),
            |(low, high), (top, bedrock)| (low.min(*bedrock), high.max(*top)),
        );
        if low > high {
            return;
        }
        self.lowest_layer = layer_of(low);
        let count = layer_of(high) - self.lowest_layer + 1;
        self.layers = vec![Layer::open(); count as usize];
    }

    /// The east and north faces of column `(x, y)`.
    fn walls(&mut self, probe: &mut impl Probe, x: usize, y: usize) {
        let here = self.surfaces_at(x, y);
        for (face, neighbour) in [(Face::East, (x + 1, y)), (Face::North, (x, y + 1))] {
            let there = (neighbour.0 < COLUMNS && neighbour.1 < COLUMNS)
                .then(|| self.surfaces_at(neighbour.0, neighbour.1))
                .flatten();
            let stands =
                |surfaces: Surfaces| surfaces.is_some_and(|(top, bedrock)| top - bedrock > STANDS);
            if !stands(here) && !stands(there) {
                continue;
            }
            let span = [here, there].into_iter().flatten().fold(
                (f32::INFINITY, f32::NEG_INFINITY),
                |(low, high), (top, bedrock)| (low.min(bedrock), high.max(top)),
            );
            for layer in layer_of(span.0)..=layer_of(span.1) {
                if self.has_layer(layer) && self.face_closed(probe, face, (x, y), layer) {
                    self.set(face, (x, y), layer);
                }
            }
        }
    }

    /// The top faces of column `(x, y)` between its bedrock and its top.
    fn floors(&mut self, probe: &mut impl Probe, x: usize, y: usize) {
        let Some((top, bedrock)) = self.surfaces_at(x, y) else {
            return;
        };
        if top - bedrock <= FLOORED {
            return;
        }
        for layer in layer_of(bedrock)..=layer_of(top) {
            if self.has_layer(layer) && self.face_closed(probe, Face::Top, (x, y), layer) {
                self.set(Face::Top, (x, y), layer);
            }
        }
    }

    fn has_layer(&self, layer: i32) -> bool {
        usize::try_from(layer - self.lowest_layer).is_ok_and(|index| index < self.layers.len())
    }

    fn set(&mut self, face: Face, (x, y): (usize, usize), layer: i32) {
        let layer = &mut self.layers[(layer - self.lowest_layer) as usize];
        let plane = match face {
            Face::East => &mut layer.east,
            Face::North => &mut layer.north,
            Face::Top => &mut layer.top,
        };
        plane[y] |= 1 << x;
    }

    /// Whether every ray across `face` of the cell of column `(x, y)` at `layer` is blocked,
    /// both ways: from the cell's middle to its neighbour's.
    fn face_closed(
        &self,
        probe: &mut impl Probe,
        face: Face,
        (x, y): (usize, usize),
        layer: i32,
    ) -> bool {
        let [west, south] = [
            self.corner[0] + x as f32 * CELL,
            self.corner[1] + y as f32 * CELL,
        ];
        let floor = layer as f32 * CELL;
        let half = CELL / 2.0;
        for first in 0..FACE_POINTS {
            for second in 0..FACE_POINTS {
                let (a, b) = (offset(first), offset(second));
                let (from, to) = match face {
                    Face::East => (
                        [west + half, south + a, floor + b],
                        [west + CELL + half, south + a, floor + b],
                    ),
                    Face::North => (
                        [west + a, south + half, floor + b],
                        [west + a, south + CELL + half, floor + b],
                    ),
                    Face::Top => (
                        [west + a, south + b, floor + half],
                        [west + a, south + b, floor + CELL + half],
                    ),
                };
                if !blocked(probe, from, to) || !blocked(probe, to, from) {
                    return false;
                }
            }
        }
        true
    }

    fn tile(&mut self) -> Tile {
        let bedrock = (0..TILE_COLUMNS)
            .map(|index| {
                self.columns
                    .get(index)
                    .copied()
                    .flatten()
                    .map_or(UNKNOWN, |(_, bedrock)| units(bedrock))
            })
            .collect();
        let layers = std::mem::take(&mut self.layers);
        debug_assert!(layers.iter().all(|layer| layer.east.len() == PLANE_WORDS));
        Tile {
            bedrock,
            lowest_layer: self.lowest_layer as i16,
            layers,
        }
    }
}

/// A face of a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Face {
    East,
    North,
    Top,
}

/// The `index`th point across a face, from its edge.
fn offset(index: usize) -> f32 {
    FACE_STEP / 2.0 + index as f32 * FACE_STEP
}

fn layer_of(z: f32) -> i32 {
    (z / CELL).floor() as i32
}

/// Metres as the map's bedrock units, kept inside what the file holds.
fn units(metres: f32) -> i16 {
    (metres / UNIT)
        .floor()
        .clamp(f32::from(i16::MIN + 1), f32::from(i16::MAX)) as i16
}

/// A column's walk down at `at`: its first and last surface; none when nothing is hit.
fn surfaces(probe: &mut impl Probe, at: [f32; 2]) -> Surfaces {
    let mut from = [at[0], at[1], SKY];
    let to = [at[0], at[1], DEPTH];
    let mut found: Surfaces = None;
    for _ in 0..MAX_SURFACES {
        let Some(hit) = probe.first_hit(from, to) else {
            break;
        };
        let height = hit.at[2];
        found = Some((found.map_or(height, |(top, _)| top), height));
        from = [at[0], at[1], height - BELOW_HIT];
        if from[2] <= DEPTH {
            break;
        }
    }
    found
}
