// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The occlusion map's file: it reads back as written, and anything wrong is refused whole.
use super::*;

/// A made-up build: no game was baked here.
const BUILD: Build = [1, 2, 3, 4, 5, 6, 7, 8];

/// A small map: a hill of bedrock in one tile, a walled room in another, one tile unknown.
fn town() -> OcclusionMap {
    let mut hill = Tile::unknown();
    for (index, unit) in hill.bedrock.iter_mut().enumerate() {
        let (x, y) = (index % COLUMNS, index / COLUMNS);
        *unit = (x.min(y) * 4) as i16;
    }
    let mut room = Tile::unknown();
    room.bedrock.fill(0);
    room.lowest_layer = -1;
    let mut layer = Layer::open();
    layer.east[10] = 0b1111 << 20;
    layer.north[12] = u64::MAX;
    layer.top[3] = 1;
    room.layers = vec![Layer::open(), layer];
    OcclusionMap {
        build: BUILD,
        origin: [-4096.0, -4096.0],
        across: 3,
        down: 1,
        tiles: vec![Some(hill), None, Some(room)],
    }
}

#[test]
fn a_map_reads_back_as_it_was_written() {
    let map = town();
    let bytes = encode(&map);
    assert_eq!(decode(&bytes), Ok(map));
}

#[test]
fn a_flat_tile_codes_small() {
    let mut flat = Tile::unknown();
    flat.bedrock.fill(40);
    let map = OcclusionMap {
        build: BUILD,
        origin: [0.0, 0.0],
        across: 1,
        down: 1,
        tiles: vec![Some(flat)],
    };
    let bytes = encode(&map);
    const SMALL: usize = 128;
    assert!(bytes.len() < SMALL, "{} bytes", bytes.len());
    assert_eq!(decode(&bytes), Ok(map));
}

#[test]
fn a_wrong_magic_format_or_grid_is_refused() {
    let bytes = encode(&town());
    let mut magic = bytes.clone();
    magic[0] = b'X';
    assert_eq!(decode(&magic), Err(OcclusionError::Magic));
    let mut format = bytes.clone();
    format[4] = 9;
    assert_eq!(decode(&format), Err(OcclusionError::Format(9)));
    let mut grid = bytes.clone();
    const CELL_AT: usize = 14;
    grid[CELL_AT..CELL_AT + 4].copy_from_slice(&3.0f32.to_le_bytes());
    assert_eq!(decode(&grid), Err(OcclusionError::Grid));
}

#[test]
fn a_damaged_or_cut_file_is_refused() {
    let bytes = encode(&town());
    let mut damaged = bytes.clone();
    let last = damaged.len() - 1;
    damaged[last] ^= 0xFF;
    assert_eq!(decode(&damaged), Err(OcclusionError::Damaged(2)));
    assert!(decode(&bytes[..bytes.len() - 1]).is_err());
    assert_eq!(decode(&bytes[..20]), Err(OcclusionError::Truncated));
}

#[test]
fn too_many_tiles_are_refused() {
    let mut bytes = encode(&town());
    const ACROSS_AT: usize = 26;
    bytes[ACROSS_AT..ACROSS_AT + 2].copy_from_slice(&(MAX_TILES_ALONG + 1).to_le_bytes());
    assert_eq!(decode(&bytes), Err(OcclusionError::Size));
}
