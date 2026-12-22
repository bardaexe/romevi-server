// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The occlusion map read back from its file: all of it, or nothing.
use super::encode::{BEDROCK_WIDTH, ENTRY, PLANE_WIDTH};
use super::runs::{Reader, crc32, decode as runs};
use super::{
    CELL, FORMAT, Layer, MAGIC, MAX_LAYERS, MAX_TILES_ALONG, OcclusionError, OcclusionMap,
    PLANE_WORDS, TILE_COLUMNS, Tile, UNIT, UNKNOWN,
};

/// The map in `bytes`, or why it is refused: a wrong magic, format, grid or size, a tile whose
/// CRC-32 does not match or that does not read whole.
pub fn decode(bytes: &[u8]) -> Result<OcclusionMap, OcclusionError> {
    let mut reader = Reader::new(bytes);
    let mut map = header(&mut reader)?;
    let count = usize::from(map.across) * usize::from(map.down);
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        entries.push((reader.u32()?, reader.u32()?, reader.u32()?));
    }
    let table_end = HEADER + count * ENTRY;
    for (index, (start, length, crc)) in entries.into_iter().enumerate() {
        if length == 0 {
            map.tiles.push(None);
            continue;
        }
        let (start, length) = (start as usize, length as usize);
        let end = start.checked_add(length).ok_or(OcclusionError::Size)?;
        if start < table_end || end > bytes.len() {
            return Err(OcclusionError::Size);
        }
        let record = &bytes[start..end];
        if crc32(record) != crc {
            return Err(OcclusionError::Damaged(index));
        }
        map.tiles.push(Some(
            tile(record).map_err(|_| OcclusionError::Damaged(index))?,
        ));
    }
    Ok(map)
}

/// The header's bytes.
const HEADER: usize = 34;

fn header(reader: &mut Reader) -> Result<OcclusionMap, OcclusionError> {
    if reader.array::<4>().ok() != Some(MAGIC) {
        return Err(OcclusionError::Magic);
    }
    let format = reader.u16()?;
    if format != FORMAT {
        return Err(OcclusionError::Format(format));
    }
    let build = reader.array()?;
    let cell = reader.f32()?;
    let origin = [reader.f32()?, reader.f32()?];
    let (across, down) = (reader.u16()?, reader.u16()?);
    let unit = reader.f32()?;
    if cell != CELL || unit != UNIT {
        return Err(OcclusionError::Grid);
    }
    if across > MAX_TILES_ALONG || down > MAX_TILES_ALONG || !origin.iter().all(|c| c.is_finite()) {
        return Err(OcclusionError::Size);
    }
    Ok(OcclusionMap {
        build,
        origin,
        across,
        down,
        tiles: Vec::new(),
    })
}

fn tile(record: &[u8]) -> Result<Tile, OcclusionError> {
    let mut reader = Reader::new(record);
    let (low, high) = (reader.i16()?, reader.i16()?);
    let lowest_layer = reader.i16()?;
    let count = reader.u16()?;
    if count > MAX_LAYERS {
        return Err(OcclusionError::Size);
    }
    let deltas = runs(&mut reader, BEDROCK_WIDTH, TILE_COLUMNS)?;
    let bedrock: Vec<i16> = deltas
        .iter()
        .scan(0i16, |before, delta| {
            *before = before.wrapping_add(*delta as u16 as i16);
            Some(*before)
        })
        .collect();
    let mut layers = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        layers.push(Layer {
            east: runs(&mut reader, PLANE_WIDTH, PLANE_WORDS)?,
            north: runs(&mut reader, PLANE_WIDTH, PLANE_WORDS)?,
            top: runs(&mut reader, PLANE_WIDTH, PLANE_WORDS)?,
        });
    }
    let tile = Tile {
        bedrock,
        lowest_layer,
        layers,
    };
    let range = tile.bedrock_range().unwrap_or((UNKNOWN, UNKNOWN));
    if !reader.done() || range != (low, high) {
        return Err(OcclusionError::Size);
    }
    Ok(tile)
}
