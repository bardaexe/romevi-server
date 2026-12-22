// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The occlusion map written as its file.
use super::runs::{crc32, encode as runs};
use super::{CELL, FORMAT, MAGIC, OcclusionMap, PLANE_WORDS, TILE_COLUMNS, Tile, UNIT, UNKNOWN};

/// The bytes of a bedrock word.
pub(super) const BEDROCK_WIDTH: usize = 2;
/// The bytes of a bit plane's word.
pub(super) const PLANE_WIDTH: usize = 8;
/// The bytes of a table entry: place, length and CRC-32.
pub(super) const ENTRY: usize = 12;

/// `map` as its file. A map whose tiles do not fill its size, or whose tiles are not whole, is
/// written as far as it goes: [`super::decode`] refuses it.
pub fn encode(map: &OcclusionMap) -> Vec<u8> {
    let mut out = header(map);
    let table_at = out.len();
    out.resize(table_at + map.tiles.len() * ENTRY, 0);
    for (index, tile) in map.tiles.iter().enumerate() {
        let Some(tile) = tile else {
            continue;
        };
        let start = out.len();
        write_tile(tile, &mut out);
        let entry = table_at + index * ENTRY;
        let length = (out.len() - start) as u32;
        let crc = crc32(&out[start..]);
        out[entry..entry + 4].copy_from_slice(&(start as u32).to_le_bytes());
        out[entry + 4..entry + 8].copy_from_slice(&length.to_le_bytes());
        out[entry + 8..entry + 12].copy_from_slice(&crc.to_le_bytes());
    }
    out
}

fn header(map: &OcclusionMap) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&FORMAT.to_le_bytes());
    out.extend_from_slice(&map.build);
    out.extend_from_slice(&CELL.to_le_bytes());
    out.extend_from_slice(&map.origin[0].to_le_bytes());
    out.extend_from_slice(&map.origin[1].to_le_bytes());
    out.extend_from_slice(&map.across.to_le_bytes());
    out.extend_from_slice(&map.down.to_le_bytes());
    out.extend_from_slice(&UNIT.to_le_bytes());
    out
}

fn write_tile(tile: &Tile, out: &mut Vec<u8>) {
    let (low, high) = tile.bedrock_range().unwrap_or((UNKNOWN, UNKNOWN));
    out.extend_from_slice(&low.to_le_bytes());
    out.extend_from_slice(&high.to_le_bytes());
    out.extend_from_slice(&tile.lowest_layer.to_le_bytes());
    out.extend_from_slice(&(tile.layers.len() as u16).to_le_bytes());
    let deltas: Vec<u64> = deltas(&tile.bedrock).map(u64::from).collect();
    runs(&deltas, BEDROCK_WIDTH, out);
    for layer in &tile.layers {
        for plane in [&layer.east, &layer.north, &layer.top] {
            runs(&plane[..PLANE_WORDS.min(plane.len())], PLANE_WIDTH, out);
        }
    }
}

/// Each column's bedrock less the one before it (wrapping, so [`UNKNOWN`] codes too).
fn deltas(bedrock: &[i16]) -> impl Iterator<Item = u16> + '_ {
    bedrock
        .iter()
        .take(TILE_COLUMNS)
        .scan(0i16, |before, unit| {
            let delta = unit.wrapping_sub(*before);
            *before = *unit;
            Some(delta as u16)
        })
}
