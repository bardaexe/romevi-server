// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The baked map: a made-up town (a hill of bedrock, a house of walls with a door and a roof, a
//! bridge over a road, rough land without walls, an unknown tile) gives the right answer for a
//! table of point pairs; crossing a tile whole gives the same answers as column by column, and
//! the cache the same as no cache. Nothing here comes from the game.
use std::sync::Arc;

use romevi_session::occlusion::{COLUMNS, Layer, OcclusionMap, Tile, UNIT};

use super::{eye, person};
use crate::world::sight::Occluders;
use crate::world::sight::cells::{Cells, clear_uncached};
use crate::world::sight::map::Map;
use crate::world::sight::scene::{Ground, Scene};
use crate::world::sight::verdict::{Rays, Reason, by_rays};

/// The hill's columns along x, and its height in metres.
const HILL: std::ops::Range<usize> = 20..30;
const HILL_HEIGHT: f32 = 20.0;
/// The house's cells along x and y, and its door's column in the south wall.
const HOUSE_X: std::ops::Range<usize> = 40..45;
const HOUSE_Y: std::ops::Range<usize> = 10..15;
const DOOR: usize = 42;
/// The house's walls stand in layers 0 and 1 (4 m); its roof is layer 1's top.
const HOUSE_LAYERS: usize = 2;
/// The bridge's deck: columns of the second tile, and the layer whose top it is (10 m up).
const DECK_X: std::ops::Range<usize> = 10..20;
const DECK_Y: std::ops::Range<usize> = 20..40;
const DECK_LAYER: usize = 4;
/// A standing person's eye height above the ground, for the table.
const STANDING: f32 = 1.7;

fn set(plane: &mut [u64], x: usize, y: usize) {
    plane[y] |= 1 << x;
}

fn flat(height_units: i16) -> Tile {
    let mut tile = Tile::unknown();
    tile.bedrock.fill(height_units);
    tile
}

/// The first tile: the hill and the house.
fn hill_and_house() -> Tile {
    let mut tile = flat(0);
    for y in 0..COLUMNS {
        for x in HILL {
            tile.bedrock[y * COLUMNS + x] = (HILL_HEIGHT / UNIT) as i16;
        }
    }
    let mut layers = vec![Layer::open(); HOUSE_LAYERS];
    for layer in &mut layers {
        for y in HOUSE_Y {
            set(&mut layer.east, HOUSE_X.start - 1, y);
            set(&mut layer.east, HOUSE_X.end - 1, y);
        }
        for x in HOUSE_X {
            if x != DOOR {
                set(&mut layer.north, x, HOUSE_Y.start - 1);
            }
            set(&mut layer.north, x, HOUSE_Y.end - 1);
        }
    }
    for x in HOUSE_X {
        for y in HOUSE_Y {
            set(&mut layers[HOUSE_LAYERS - 1].top, x, y);
        }
    }
    tile.layers = layers;
    tile
}

/// The second tile: a road under a bridge's deck.
fn bridge() -> Tile {
    let mut tile = flat(0);
    tile.layers = vec![Layer::open(); DECK_LAYER + 1];
    for x in DECK_X {
        for y in DECK_Y {
            set(&mut tile.layers[DECK_LAYER].top, x, y);
        }
    }
    tile
}

/// The third tile: rough land, no walls.
fn rough() -> Tile {
    let mut tile = Tile::unknown();
    const ROUGHNESS: usize = 37;
    for (index, unit) in tile.bedrock.iter_mut().enumerate() {
        *unit = ((index * 7 + index / COLUMNS * 13) % ROUGHNESS) as i16;
    }
    tile
}

fn town() -> Map {
    Map::of(OcclusionMap {
        build: [0; 8],
        origin: [0.0, 0.0],
        across: 4,
        down: 1,
        tiles: vec![Some(hill_and_house()), Some(bridge()), Some(rough()), None],
    })
}

#[test]
fn the_town_blocks_what_its_walls_hills_roofs_and_decks_block() {
    let map = town();
    let ground = |x: f32, y: f32| [x, y, STANDING];
    // (from, to, blocked, what)
    let table: &[([f32; 3], [f32; 3], bool, &str)] = &[
        (ground(10.0, 5.0), ground(30.0, 5.0), false, "open ground"),
        (
            ground(30.0, 100.0),
            ground(70.0, 100.0),
            true,
            "through the hill",
        ),
        (
            [30.0, 100.0, 30.0],
            [70.0, 100.0, 30.0],
            false,
            "over the hill",
        ),
        (
            ground(100.0, 25.0),
            ground(85.0, 25.0),
            true,
            "through the house's wall",
        ),
        (
            ground(85.0, 10.0),
            ground(85.0, 25.0),
            false,
            "through the door",
        ),
        (
            ground(85.0, 25.0),
            [85.0, 25.0, 20.0],
            true,
            "through the roof",
        ),
        (
            ground(150.0, 30.0),
            ground(150.0, 90.0),
            false,
            "under the bridge",
        ),
        (
            ground(158.0, 60.0),
            [158.0, 60.0, 20.0],
            true,
            "through the deck",
        ),
        (
            ground(10.0, 5.0),
            [10.0, 50.0, -5.0],
            true,
            "into the ground",
        ),
        (
            ground(400.0, 5.0),
            ground(500.0, 90.0),
            false,
            "the unknown tile",
        ),
    ];
    for (from, to, blocked, what) in table {
        assert_eq!(map.blocked(*from, *to), *blocked, "{what}");
        assert_eq!(map.blocked(*to, *from), *blocked, "{what}, the other way");
    }
}

/// A small fixed-seed generator: the same rays every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self, low: f32, high: f32) -> f32 {
        const MULTIPLIER: u64 = 6_364_136_223_846_793_005;
        const INCREMENT: u64 = 1_442_695_040_888_963_407;
        const FRACTION_BITS: u32 = 24;
        self.0 = self.0.wrapping_mul(MULTIPLIER).wrapping_add(INCREMENT);
        let fraction =
            (self.0 >> (u64::BITS - FRACTION_BITS)) as f32 / (1u64 << FRACTION_BITS) as f32;
        low + (high - low) * fraction
    }

    fn point(&mut self) -> [f32; 3] {
        const ACROSS: f32 = 520.0;
        const DOWN: f32 = 130.0;
        const LOW: f32 = -2.0;
        const HIGH: f32 = 30.0;
        [
            self.next(-10.0, ACROSS),
            self.next(-10.0, DOWN),
            self.next(LOW, HIGH),
        ]
    }
}

/// How many random rays the comparisons take.
const RANDOM_RAYS: usize = 4000;
const SEED: u64 = 0x5EED;

#[test]
fn crossing_a_tile_whole_agrees_with_column_by_column() {
    let map = town();
    let mut rng = Rng(SEED);
    let mut blocked = 0;
    for _ in 0..RANDOM_RAYS {
        let (from, to) = (rng.point(), rng.point());
        let answer = map.blocked(from, to);
        assert_eq!(
            answer,
            map.blocked_column_by_column(from, to),
            "{from:?} to {to:?}"
        );
        blocked += usize::from(answer);
    }
    assert!(
        blocked > 0 && blocked < RANDOM_RAYS,
        "{blocked} of {RANDOM_RAYS} blocked"
    );
}

#[test]
fn the_cache_gives_the_answers_marching_gives() {
    let map = town();
    let cells = Cells::of(1).unwrap();
    let mut rng = Rng(SEED + 1);
    for _ in 0..RANDOM_RAYS {
        let (from, to) = (rng.point(), rng.point());
        let fresh = clear_uncached(&map, from, to);
        assert_eq!(cells.clear(&map, from, to), fresh);
        assert_eq!(cells.clear(&map, from, to), fresh, "asked again");
    }
    let (asked, marched) = cells.counts();
    assert_eq!(asked, 2 * RANDOM_RAYS as u64);
    assert!(marched <= RANDOM_RAYS as u64);
}

#[test]
fn a_scene_with_the_map_hides_a_player_behind_the_hill_and_shows_them_over_it() {
    let ground = Ground {
        map: Some(Arc::new(town())),
        cells: Cells::of(1).map(Arc::new),
        source: "a test".to_owned(),
    };
    let scene = Scene::with_ground(&Occluders::default(), 1, ground);
    assert!(!scene.is_empty());
    const MARGIN: f32 = 3.0;
    const LOOKAHEAD: f32 = 0.75;
    let judge = |from: [f32; 3], to: [f32; 3]| {
        let mut rays = Rays::new(&scene, 0, None);
        by_rays(&eye(from), &person(to), (MARGIN, LOOKAHEAD), &mut rays).unwrap()
    };
    assert_eq!(
        judge([20.0, 100.0, 0.0], [80.0, 100.0, 0.0]),
        Reason::Hidden
    );
    assert_eq!(
        judge([20.0, 100.0, 0.0], [30.0, 110.0, 0.0]),
        Reason::ClearNow
    );
    // From the hill's edge, the far side is in sight.
    assert_eq!(
        judge([59.5, 100.0, 20.0], [80.0, 100.0, 0.0]),
        Reason::ClearNow
    );
}
