// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The bake's files: each tile baked is written alone (a map of one tile), so a bake that stops
//! goes on where it stopped; the tiles of the area are then joined into `occlusion.rvo`, the
//! file the owner puts beside server.toml. Tiles sit on one grid ([`GRID_ORIGIN`]), so bakes of
//! different areas line up.
use std::path::{Path, PathBuf};

use romevi_session::occlusion::{Build, MAX_TILES_ALONG, OcclusionMap, TILE, Tile, decode, encode};

/// The grid's south-west corner, in world metres: [`MAX_TILES_ALONG`] tiles each way round 0.
pub(crate) const GRID_ORIGIN: f32 = -(MAX_TILES_ALONG as f32) * TILE / 2.0;
/// The joined map's name in the bake's folder.
pub(crate) const JOINED: &str = "occlusion.rvo";

/// A tile of the grid: x and y, in tiles from [`GRID_ORIGIN`].
pub(crate) type TileAt = (i32, i32);

/// The tiles an area takes: its lowest and highest tile, both included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Area {
    pub(crate) low: TileAt,
    pub(crate) high: TileAt,
}

impl Area {
    /// The tiles that cover the rectangle from `(x0, y0)` to `(x1, y1)`, in world metres, kept
    /// on the grid; none for one that is not a rectangle on it.
    pub(crate) fn of(x0: f32, y0: f32, x1: f32, y1: f32) -> Option<Self> {
        let finite = [x0, y0, x1, y1].iter().all(|c| c.is_finite());
        let (low, high) = (
            tile_of(x0.min(x1), y0.min(y1)),
            tile_of(x0.max(x1), y0.max(y1)),
        );
        let on_grid = |tile: TileAt| {
            (0..i32::from(MAX_TILES_ALONG)).contains(&tile.0)
                && (0..i32::from(MAX_TILES_ALONG)).contains(&tile.1)
        };
        (finite && on_grid(low) && on_grid(high)).then_some(Self { low, high })
    }

    /// Its tiles, row by row from the south.
    pub(crate) fn tiles(&self) -> impl Iterator<Item = TileAt> + '_ {
        (self.low.1..=self.high.1)
            .flat_map(move |y| (self.low.0..=self.high.0).map(move |x| (x, y)))
    }
}

/// The tile a place is in.
pub(crate) fn tile_of(x: f32, y: f32) -> TileAt {
    (
        ((x - GRID_ORIGIN) / TILE).floor() as i32,
        ((y - GRID_ORIGIN) / TILE).floor() as i32,
    )
}

/// A tile's south-west corner, in world metres.
pub(crate) fn corner((x, y): TileAt) -> [f32; 2] {
    [GRID_ORIGIN + x as f32 * TILE, GRID_ORIGIN + y as f32 * TILE]
}

fn tile_path(folder: &Path, (x, y): TileAt) -> PathBuf {
    folder.join(format!("tile_{x}_{y}.rvo"))
}

/// `tile` written for `build`.
pub(crate) fn write_tile(
    folder: &Path,
    at: TileAt,
    build: Build,
    tile: Tile,
) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let map = OcclusionMap {
        build,
        origin: corner(at),
        across: 1,
        down: 1,
        tiles: vec![Some(tile)],
    };
    std::fs::write(tile_path(folder, at), encode(&map))
}

/// Tile `at` as a bake for `build` wrote it; none when it is not there, is damaged or was
/// baked from another build (then it is baked again).
pub(crate) fn read_tile(folder: &Path, at: TileAt, build: Build) -> Option<Tile> {
    let map = decode(&std::fs::read(tile_path(folder, at)).ok()?).ok()?;
    if map.build != build || map.origin != corner(at) {
        return None;
    }
    map.tiles.into_iter().next().flatten()
}

/// The next tile of `area` not baked yet.
pub(crate) fn next_tile(folder: &Path, area: &Area, build: Build) -> Option<TileAt> {
    area.tiles()
        .find(|at| read_tile(folder, *at, build).is_none())
}

/// The area's tiles joined into one map (a tile not baked is unknown).
pub(crate) fn join(folder: &Path, area: &Area, build: Build) -> OcclusionMap {
    OcclusionMap {
        build,
        origin: corner(area.low),
        across: (area.high.0 - area.low.0 + 1) as u16,
        down: (area.high.1 - area.low.1 + 1) as u16,
        tiles: area
            .tiles()
            .map(|at| read_tile(folder, at, build))
            .collect(),
    }
}

/// The joined map written as [`JOINED`] in `folder`; its path.
pub(crate) fn write_joined(folder: &Path, area: &Area, build: Build) -> std::io::Result<PathBuf> {
    let path = folder.join(JOINED);
    std::fs::write(&path, encode(&join(folder, area, build)))?;
    Ok(path)
}
