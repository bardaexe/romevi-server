// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The bake over a made-up world (rough ground with a hill, a house of walls with a door, a
//! glass wall and a roof, a bridge's deck), its rays a plain function: the tile it makes says
//! what that world blocks; a bake that stops and goes on writes the same file; the switches
//! read. Nothing here comes from the game.
use romevi_session::occlusion::{COLUMNS, Tile, UNIT, decode};

use super::asked;
use super::bake::{Hit, Probe, TileBake};
use super::store::{self, Area, TileAt};

/// The tile the tests bake: its corner is the world's (0, 0).
const AT: TileAt = (128, 128);
/// A made-up build: no game was baked here.
const BUILD: [u8; 8] = [9, 8, 7, 6, 5, 4, 3, 2];
/// The hill: x from 40 to 60 m, 20 m high.
const HILL: (f32, f32, f32) = (40.0, 60.0, 20.0);
/// How finely the fake ground is sampled along a ray, in metres.
const SAMPLE: f32 = 0.1;

/// A solid box, min and max corners; see-through for glass.
#[derive(Clone, Copy)]
struct Solid {
    low: [f32; 3],
    high: [f32; 3],
    see_through: bool,
}

const fn solid(low: [f32; 3], high: [f32; 3]) -> Solid {
    Solid {
        low,
        high,
        see_through: false,
    }
}

/// The house: x 80 to 90, y 20 to 30, walls inside the edge cells, a door in the south wall at
/// x 84 to 86, a glass wall at x 85.4, a roof from 4 m.
fn house() -> Vec<Solid> {
    vec![
        solid([80.25, 20.0, 0.0], [80.55, 30.0, 4.0]),
        solid([89.45, 20.0, 0.0], [89.75, 30.0, 4.0]),
        solid([80.0, 20.25, 0.0], [84.0, 20.55, 4.0]),
        solid([86.0, 20.25, 0.0], [90.0, 20.55, 4.0]),
        solid([80.0, 29.45, 0.0], [90.0, 29.75, 4.0]),
        Solid {
            see_through: true,
            ..solid([85.3, 22.0, 0.0], [85.5, 28.0, 4.0])
        },
        solid([80.0, 20.0, 4.0], [90.0, 30.0, 4.3]),
        // The bridge's deck, 10 m over the road.
        solid([100.0, 60.0, 10.0], [120.0, 80.0, 10.5]),
    ]
}

struct World {
    solids: Vec<Solid>,
    rays: usize,
}

fn ground(x: f32, _y: f32) -> f32 {
    if (HILL.0..HILL.1).contains(&x) {
        HILL.2
    } else {
        0.0
    }
}

impl World {
    fn new() -> Self {
        Self {
            solids: house(),
            rays: 0,
        }
    }
}

/// Where the segment enters `solid`, as a share of it; none when it misses or starts inside.
fn enters(solid: &Solid, from: [f32; 3], to: [f32; 3]) -> Option<f32> {
    let (mut near, mut far) = (0.0f32, 1.0f32);
    for axis in 0..3 {
        let along = to[axis] - from[axis];
        if along == 0.0 {
            if from[axis] < solid.low[axis] || from[axis] > solid.high[axis] {
                return None;
            }
            continue;
        }
        let (mut t0, mut t1) = (
            (solid.low[axis] - from[axis]) / along,
            (solid.high[axis] - from[axis]) / along,
        );
        if t0 > t1 {
            std::mem::swap(&mut t0, &mut t1);
        }
        near = near.max(t0);
        far = far.min(t1);
    }
    (near <= far && near > 0.0).then_some(near)
}

impl Probe for World {
    fn first_hit(&mut self, from: [f32; 3], to: [f32; 3]) -> Option<Hit> {
        self.rays += 1;
        let at = |t: f32| [0, 1, 2].map(|axis| from[axis] + (to[axis] - from[axis]) * t);
        let mut best: Option<(f32, bool)> = None;
        for solid in &self.solids {
            if let Some(t) = enters(solid, from, to)
                && best.is_none_or(|(best, _)| t < best)
            {
                best = Some((t, solid.see_through));
            }
        }
        // The ground: below it is solid; a ray that starts below it meets nothing of it.
        let ground_at = |t: f32| {
            let point = at(t);
            point[2] - ground(point[0], point[1])
        };
        if ground_at(0.0) >= 0.0 {
            let length = ((to[0] - from[0]).powi(2) + (to[1] - from[1]).powi(2)).sqrt();
            let steps = (length / SAMPLE).ceil().max(1.0) as usize;
            let vertical = length == 0.0;
            let mut hit = None;
            if vertical {
                let height = ground(from[0], from[1]);
                if from[2] >= height && to[2] < height {
                    hit = Some((from[2] - height) / (from[2] - to[2]));
                }
            } else {
                hit = (1..=steps)
                    .map(|step| step as f32 / steps as f32)
                    .find(|t| ground_at(*t) < 0.0);
            }
            if let Some(t) = hit
                && best.is_none_or(|(best, _)| t < best)
            {
                best = Some((t, false));
            }
        }
        best.map(|(t, see_through)| Hit {
            at: at(t),
            see_through,
        })
    }
}

fn baked(world: &mut World) -> Tile {
    let mut bake = TileBake::new(store::corner(AT));
    loop {
        if let Some(tile) = bake.step(world) {
            return tile;
        }
    }
}

fn face(tile: &Tile, which: char, (x, y): (usize, usize), layer: i32) -> bool {
    let Ok(index) = usize::try_from(layer - i32::from(tile.lowest_layer)) else {
        return false;
    };
    let Some(layer) = tile.layers.get(index) else {
        return false;
    };
    let plane = match which {
        'e' => &layer.east,
        'n' => &layer.north,
        _ => &layer.top,
    };
    plane[y] >> x & 1 == 1
}

fn bedrock(tile: &Tile, (x, y): (usize, usize)) -> f32 {
    f32::from(tile.bedrock[y * COLUMNS + x]) * UNIT
}

#[test]
fn the_baked_tile_blocks_what_the_world_blocks() {
    let mut world = World::new();
    let tile = baked(&mut world);
    // Bedrock: the ground, the hill, the road under the deck, the floor under the roof.
    assert_eq!(bedrock(&tile, (5, 5)), 0.0);
    assert_eq!(bedrock(&tile, (25, 5)), HILL.2);
    assert_eq!(bedrock(&tile, (55, 35)), 0.0);
    assert_eq!(bedrock(&tile, (42, 12)), 0.0);
    for layer in [0, 1] {
        assert!(
            face(&tile, 'e', (39, 12), layer),
            "the west wall, layer {layer}"
        );
        assert!(face(&tile, 'e', (44, 12), layer), "the east wall");
        assert!(face(&tile, 'n', (41, 9), layer), "the south wall");
        assert!(!face(&tile, 'n', (42, 9), layer), "the door");
        assert!(face(&tile, 'n', (42, 14), layer), "the north wall");
        assert!(!face(&tile, 'e', (42, 12), layer), "the glass wall");
        assert!(!face(&tile, 'e', (40, 12), layer), "inside the house");
    }
    assert!(!face(&tile, 'e', (39, 12), 2), "above the walls");
    assert!(face(&tile, 't', (42, 12), 1), "the roof");
    assert!(!face(&tile, 't', (42, 12), 0), "under the roof");
    assert!(face(&tile, 't', (55, 35), 4), "the deck");
    assert!(!face(&tile, 'e', (55, 35), 0), "under the deck");
    assert!(
        !face(&tile, 'e', (19, 5), 0),
        "the hill is its bedrock, not a wall"
    );
}

/// A folder of its own, removed afterwards.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let root = std::env::temp_dir().join(format!(
            "romevi-bake-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        Self(root)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Bake the tiles of `area` in `folder` until `stop` tiles are written (all without one).
fn bake_area(folder: &std::path::Path, area: &Area, stop: Option<usize>) {
    let mut written = 0;
    while let Some(at) = store::next_tile(folder, area, BUILD) {
        if stop == Some(written) {
            return;
        }
        let mut world = World::new();
        let mut bake = TileBake::new(store::corner(at));
        let tile = loop {
            if let Some(tile) = bake.step(&mut world) {
                break tile;
            }
        };
        store::write_tile(folder, at, BUILD, tile).unwrap();
        written += 1;
    }
    store::write_joined(folder, area, BUILD).unwrap();
}

#[test]
fn a_bake_that_stops_and_goes_on_writes_the_same_map() {
    let area = Area::of(10.0, 10.0, 200.0, 20.0).unwrap();
    assert_eq!(area.tiles().count(), 2);
    let (straight, stopped) = (Folder::new(), Folder::new());
    bake_area(&straight.0, &area, None);
    bake_area(&stopped.0, &area, Some(1));
    assert!(!stopped.0.join(store::JOINED).exists());
    bake_area(&stopped.0, &area, None);
    let read = |folder: &Folder| std::fs::read(folder.0.join(store::JOINED)).unwrap();
    assert_eq!(read(&straight), read(&stopped));
    let map = decode(&read(&straight)).unwrap();
    assert_eq!((map.across, map.down, map.build), (2, 1, BUILD));
    assert_eq!(map.origin, store::corner(AT));
    assert!(map.tiles.iter().all(Option::is_some));
}

#[test]
fn a_tile_of_another_build_is_baked_again() {
    let folder = Folder::new();
    store::write_tile(&folder.0, AT, BUILD, Tile::unknown()).unwrap();
    assert!(store::read_tile(&folder.0, AT, BUILD).is_some());
    assert!(store::read_tile(&folder.0, AT, [0; 8]).is_none());
}

#[test]
fn the_switches_read_or_say_why_not() {
    assert_eq!(asked(None, None), Ok(None));
    let (area, kind) = asked(Some("0,0,300,10,0x13,7"), Some("0xABCD, 12"))
        .unwrap()
        .unwrap();
    assert_eq!(area.tiles().count(), 3);
    assert_eq!((kind.flags, kind.options), (0x13, 7));
    assert_eq!(kind.see_through, [0xABCD, 12]);
    assert!(
        asked(Some("0,0,300,10"), None).is_err(),
        "the flags are the owner's word"
    );
    assert!(asked(Some("0,0,1e9,10,1,0"), None).is_err(), "off the grid");
    assert!(asked(Some("0,0,10,10,1,0"), Some("glass")).is_err());
}
