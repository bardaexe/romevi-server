// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The bake's steps, one a frame: a tile's collision waited for, the tile baked a few rows a
//! frame and written, and the tiles joined once every one is there.
use std::path::PathBuf;
use std::time::Instant;

use romevi_session::occlusion::{Build, TILE};
use serde_json::json;

use super::bake::TileBake;
use super::probe::{GameProbe, RayKind};
use super::store::{self, Area, TileAt};
use super::{FOCUS_HEIGHT, ROWS_PER_FRAME, SETTLE};
use crate::game::{Game, native};

/// Where a bake is.
pub(super) enum Step {
    /// Waiting for tile `at`'s collision; since when it has been loaded.
    Loading {
        at: TileAt,
        loaded: Option<Instant>,
    },
    Baking {
        at: TileAt,
        bake: TileBake,
    },
    /// Done, or stopped: nothing more is done this run.
    Over,
}

pub(super) struct Baking {
    pub(super) area: Area,
    pub(super) kind: RayKind,
    pub(super) folder: PathBuf,
    pub(super) build: Build,
    pub(super) step: Step,
}

/// The step after `step`.
pub(super) fn advance(game: &Game, baking: &Baking, step: Step) -> Step {
    match step {
        Step::Loading { at, loaded } => {
            let middle = middle(at);
            game.run(
                native!("SET_FOCUS_POS_AND_VEL"),
                &[place(middle), place([0.0; 3])],
            );
            game.run(native!("REQUEST_COLLISION_AT_COORD"), &[place(middle)]);
            let now = Instant::now();
            if !game.bool(
                native!("HAS_COLLISION_LOADED_AROUND_POSITION"),
                &[place(middle)],
            ) {
                return Step::Loading { at, loaded: None };
            }
            match loaded {
                Some(since) if now.duration_since(since) >= SETTLE => {
                    tracing::info!("occlusion bake: tile {at:?} loaded, baking");
                    Step::Baking {
                        at,
                        bake: TileBake::new(store::corner(at)),
                    }
                }
                _ => Step::Loading {
                    at,
                    loaded: Some(loaded.unwrap_or(now)),
                },
            }
        }
        Step::Baking { at, mut bake } => {
            let mut probe = GameProbe {
                game,
                kind: &baking.kind,
                cast: 0,
                failed: false,
            };
            for _ in 0..ROWS_PER_FRAME {
                let done = bake.step(&mut probe);
                if probe.failed {
                    tracing::warn!(
                        "occlusion bake: the game's ray failed; the bake stops at tile {at:?}"
                    );
                    return Step::Over;
                }
                if let Some(tile) = done {
                    return written(baking, at, tile);
                }
            }
            Step::Baking { at, bake }
        }
        Step::Over => Step::Over,
    }
}

/// Tile `at` baked: written, then the next.
fn written(baking: &Baking, at: TileAt, tile: romevi_session::occlusion::Tile) -> Step {
    if let Err(error) = store::write_tile(&baking.folder, at, baking.build, tile) {
        tracing::warn!("occlusion bake: writing tile {at:?}: {error}; the bake stops");
        return Step::Over;
    }
    tracing::info!("occlusion bake: tile {at:?} written");
    next(baking)
}

/// The next tile to load, or the join once every tile is there.
pub(super) fn next(baking: &Baking) -> Step {
    if let Some(at) = store::next_tile(&baking.folder, &baking.area, baking.build) {
        return Step::Loading { at, loaded: None };
    }
    match store::write_joined(&baking.folder, &baking.area, baking.build) {
        Ok(path) => tracing::info!(
            "occlusion bake: done; put {} beside server.toml",
            path.display()
        ),
        Err(error) => tracing::warn!("occlusion bake: joining the tiles: {error}"),
    }
    Step::Over
}

fn middle(at: TileAt) -> [f32; 3] {
    let corner = store::corner(at);
    [corner[0] + TILE / 2.0, corner[1] + TILE / 2.0, FOCUS_HEIGHT]
}

fn place(at: [f32; 3]) -> serde_json::Value {
    json!({"x": at[0], "y": at[1], "z": at[2]})
}
