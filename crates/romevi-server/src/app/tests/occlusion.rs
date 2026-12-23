// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The occlusion map at start: the owner's bake beside server.toml is loaded, one `occlusion_map`
//! names is too, a damaged one is refused and the server runs without a map; the published map
//! is taken only with its checksum and the game build the portal names.
use std::path::PathBuf;

use romevi_session::occlusion::{OcclusionMap, Tile, encode};
use serde_json::json;

use crate::app::occlusion::checked;
use crate::portal::PublishedMap;
use crate::{Server, ServerOptions};

/// A made-up build: no game was baked here.
const BUILD: [u8; 8] = [0xAB, 0xCD, 0, 1, 2, 3, 4, 5];
const BUILD_HEX: &str = "abcd000102030405";

fn server() -> Server {
    Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let root = std::env::temp_dir().join(format!(
            "romevi-occlusion-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn map() -> OcclusionMap {
    let mut tile = Tile::unknown();
    tile.bedrock.fill(0);
    OcclusionMap {
        build: BUILD,
        origin: [0.0, 0.0],
        across: 1,
        down: 1,
        tiles: vec![Some(tile)],
    }
}

/// Where the server's map came from; none without one.
fn source(server: &Server) -> Option<String> {
    server.shared.world(|world| {
        let ground = world.sight.ground();
        ground.map.as_ref().map(|_| ground.source.clone())
    })
}

#[test]
fn the_owner_s_bake_beside_server_cfg_is_loaded() {
    let folder = Folder::new();
    std::fs::write(folder.0.join("occlusion.rvo"), encode(&map())).unwrap();
    let server = server();
    server.load_occlusion_map(&folder.0, None);
    assert_eq!(source(&server).as_deref(), Some("the owner's bake"));
    assert!(server.shared.world(|world| !world.sight.scene().is_empty()));
}

#[test]
fn a_file_occlusion_map_names_is_loaded_and_none_is_no_error() {
    let folder = Folder::new();
    let server = server();
    server.load_occlusion_map(&folder.0, None);
    assert_eq!(source(&server), None);
    std::fs::write(folder.0.join("town.rvo"), encode(&map())).unwrap();
    server.set_convars([("occlusion_map".to_owned(), "town.rvo".to_owned())]);
    server.load_occlusion_map(&folder.0, None);
    assert!(source(&server).is_some());
}

#[test]
fn a_damaged_bake_is_refused_and_the_server_runs_without_a_map() {
    let folder = Folder::new();
    let mut bytes = encode(&map());
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    std::fs::write(folder.0.join("occlusion.rvo"), bytes).unwrap();
    let server = server();
    server.load_occlusion_map(&folder.0, None);
    assert_eq!(source(&server), None);
    assert!(server.shared.world(|world| world.sight.scene().is_empty()));
}

#[test]
fn the_published_map_is_taken_only_as_the_portal_describes_it() {
    let bytes = encode(&map());
    let sha256 = {
        use sha2::{Digest, Sha256};
        Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let answer = json!({"version": 3, "format": 1, "build": BUILD_HEX, "sha256": sha256});
    let published = PublishedMap::from_json(&answer).unwrap();
    assert!(published.matches(&bytes));
    assert!(!published.matches(&bytes[1..]));
    assert_eq!(checked(&bytes, &published), Ok(map()));
    let other = PublishedMap {
        build: "0000000000000000".to_owned(),
        ..published.clone()
    };
    assert!(checked(&bytes, &other).unwrap_err().contains("game build"));
    assert!(
        PublishedMap::from_json(
            &json!({"version": 3, "format": 1, "build": "xyz", "sha256": sha256})
        )
        .is_none()
    );
}

/// A town of 4 by 4 tiles: rough ground, and in every other 16 m block a house 8 m square and
/// 6 m tall with a roof.
fn blocks() -> OcclusionMap {
    use romevi_session::occlusion::{COLUMNS, Layer};
    const SIDE: u16 = 4;
    const BLOCK: usize = 8;
    const HOUSE: usize = 4;
    const LAYERS: usize = 3;
    let mut tile = Tile::unknown();
    for (index, unit) in tile.bedrock.iter_mut().enumerate() {
        *unit = (index % 5) as i16;
    }
    tile.layers = vec![Layer::open(); LAYERS];
    for (number, layer) in tile.layers.iter_mut().enumerate() {
        for y in 0..COLUMNS {
            for x in 0..COLUMNS {
                let inside = x % BLOCK < HOUSE
                    && y % BLOCK < HOUSE
                    && (x / BLOCK + y / BLOCK).is_multiple_of(2);
                if !inside {
                    continue;
                }
                if x % BLOCK == HOUSE - 1 || x % BLOCK == 0 {
                    layer.east[y] |= 1 << x;
                }
                if y % BLOCK == HOUSE - 1 || y % BLOCK == 0 {
                    layer.north[y] |= 1 << x;
                }
                if number == LAYERS - 1 {
                    layer.top[y] |= 1 << x;
                }
            }
        }
    }
    OcclusionMap {
        build: BUILD,
        origin: [0.0, 0.0],
        across: SIDE,
        down: SIDE,
        tiles: vec![Some(tile); usize::from(SIDE * SIDE)],
    }
}

/// One timing run, by hand (`cargo test --release -p romevi-server -- --ignored a_ray_s_cost
/// --nocapture`): what a ray through a built-up town costs. It prints, and asserts nothing about
/// time.
#[test]
#[ignore = "a timing run, by hand"]
fn a_ray_s_cost() {
    use crate::world::sight::cells::Cells;
    use crate::world::sight::map::Map;
    const RAYS: usize = 200_000;
    const SPAN: f32 = 500.0;
    const REACH: f32 = 250.0;
    /// Eyes and targets between 1 and 4 m up.
    const LOW: f32 = 1.0;
    const RISE: f32 = 3.0;
    let map = Map::of(blocks());
    let cells = Cells::of(64).unwrap();
    // Knuth's MMIX multiplier: a fixed-seed generator, the same rays every run.
    const MULTIPLIER: u64 = 6_364_136_223_846_793_005;
    const SEED: u64 = 0x5EED;
    const FRACTION_BITS: u32 = 24;
    let mut state = SEED;
    let mut next = move || {
        state = state.wrapping_mul(MULTIPLIER).wrapping_add(1);
        (state >> (u64::BITS - FRACTION_BITS)) as f32 / (1u64 << FRACTION_BITS) as f32
    };
    let pairs: Vec<([f32; 3], [f32; 3])> = (0..RAYS)
        .map(|_| {
            let from = [next() * SPAN, next() * SPAN, LOW + next() * RISE];
            let angle = next() * std::f32::consts::TAU;
            let length = next() * REACH;
            let to = [
                from[0] + angle.cos() * length,
                from[1] + angle.sin() * length,
                LOW + next() * RISE,
            ];
            (from, to)
        })
        .collect();
    let started = std::time::Instant::now();
    let blocked = pairs
        .iter()
        .filter(|(from, to)| map.blocked(*from, *to))
        .count();
    let marched = started.elapsed();
    let started = std::time::Instant::now();
    let _ = pairs
        .iter()
        .filter(|(from, to)| cells.clear(&map, *from, *to))
        .count();
    let _ = pairs
        .iter()
        .filter(|(from, to)| cells.clear(&map, *from, *to))
        .count();
    let cached = started.elapsed() / 2;
    println!(
        "{RAYS} rays up to {REACH} m, {blocked} blocked: {:.0} ns a ray marched, {:.0} ns through the cache",
        marched.as_nanos() as f64 / RAYS as f64,
        cached.as_nanos() as f64 / RAYS as f64,
    );
}
