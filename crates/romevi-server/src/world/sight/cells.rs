// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The shared cache of the map's rays round a pair: the "clear around" rays (between points
//! round the eye and round the target) are tested against the map between those points snapped
//! to their 2 m cell's middle and to [`RISE`] in height, so viewers near each other looking at
//! targets near each other ask the same rays, and each is marched once. The map never changes,
//! so an answer never goes stale; with or without the cache the answers are the same (the
//! snapping is the same either way). The occluder boxes are tested directly, outside it.
//!
//! One word a slot, written and read without a lock: the key's hash with its low bits holding
//! "filled" and the answer. Two keys that share a slot take turns; a hash that two keys share
//! is about one in 2^62.
use std::sync::atomic::{AtomicU64, Ordering};

use romevi_session::occlusion::CELL;

use super::map::Map;

/// The height a snapped point is rounded to, in metres.
pub(crate) const RISE: f32 = 0.5;
/// A slot's bit that says it holds an answer.
const FILLED: u64 = 0b10;
/// A slot's bit that holds the answer: the ray is clear.
const CLEAR: u64 = 0b01;
/// The bits of a slot that are not the hash.
const FLAGS: u64 = FILLED | CLEAR;
/// The bytes of a megabyte.
const MEGABYTE: usize = 1 << 20;
/// splitmix64's constants (Steele, Lea and Flood): a fast, well mixed 64-bit hash step.
const MIX_ADD: u64 = 0x9E37_79B9_7F4A_7C15;
const MIX_FIRST: u64 = 0xBF58_476D_1CE4_E5B9;
const MIX_SECOND: u64 = 0x94D0_49BB_1331_11EB;

/// The cache, sized once.
#[derive(Debug)]
pub(crate) struct Cells {
    slots: Vec<AtomicU64>,
    /// Rays asked, and of them those marched (not found in the cache).
    asked: AtomicU64,
    marched: AtomicU64,
}

/// A point snapped: its column and its height in [`RISE`]s.
type Snapped = [i32; 3];

impl Cells {
    /// A cache of `megabytes`; none for 0.
    pub(crate) fn of(megabytes: usize) -> Option<Self> {
        let count = megabytes * MEGABYTE / std::mem::size_of::<AtomicU64>();
        (count > 0).then(|| Self {
            slots: (0..count).map(|_| AtomicU64::new(0)).collect(),
            asked: AtomicU64::new(0),
            marched: AtomicU64::new(0),
        })
    }

    /// Rays asked since the server started, and of them those marched.
    pub(crate) fn counts(&self) -> (u64, u64) {
        (
            self.asked.load(Ordering::Relaxed),
            self.marched.load(Ordering::Relaxed),
        )
    }

    /// How many bytes it takes.
    pub(crate) fn bytes(&self) -> usize {
        self.slots.len() * std::mem::size_of::<AtomicU64>()
    }

    /// Whether the map leaves the ray between `from` and `to`, snapped, clear.
    pub(crate) fn clear(&self, map: &Map, from: [f32; 3], to: [f32; 3]) -> bool {
        let (from, to) = (snap(map, from), snap(map, to));
        let hash = hash(from, to);
        let slot = &self.slots[(hash % self.slots.len() as u64) as usize];
        let key = hash & !FLAGS;
        self.asked.fetch_add(1, Ordering::Relaxed);
        let held = slot.load(Ordering::Relaxed);
        if held & FILLED != 0 && held & !FLAGS == key {
            return held & CLEAR != 0;
        }
        self.marched.fetch_add(1, Ordering::Relaxed);
        let clear = !map.blocked(place(map, from), place(map, to));
        let answer = if clear { CLEAR } else { 0 };
        slot.store(key | FILLED | answer, Ordering::Relaxed);
        clear
    }
}

/// Without a cache: the same snapped ray, marched.
pub(crate) fn clear_uncached(map: &Map, from: [f32; 3], to: [f32; 3]) -> bool {
    !map.blocked(place(map, snap(map, from)), place(map, snap(map, to)))
}

fn snap(map: &Map, at: [f32; 3]) -> Snapped {
    [
        ((at[0] - map.origin[0]) / CELL).floor() as i32,
        ((at[1] - map.origin[1]) / CELL).floor() as i32,
        (at[2] / RISE).floor() as i32,
    ]
}

/// The middle of a snapped point's cell and rise.
fn place(map: &Map, snapped: Snapped) -> [f32; 3] {
    const MIDDLE: f32 = 0.5;
    [
        map.origin[0] + (snapped[0] as f32 + MIDDLE) * CELL,
        map.origin[1] + (snapped[1] as f32 + MIDDLE) * CELL,
        (snapped[2] as f32 + MIDDLE) * RISE,
    ]
}

fn hash(from: Snapped, to: Snapped) -> u64 {
    from.iter()
        .chain(&to)
        .fold(0u64, |hash, part| mix(hash ^ u64::from(*part as u32)))
}

fn mix(value: u64) -> u64 {
    let mut value = value.wrapping_add(MIX_ADD);
    value = (value ^ (value >> 30)).wrapping_mul(MIX_FIRST);
    value = (value ^ (value >> 27)).wrapping_mul(MIX_SECOND);
    value ^ (value >> 31)
}
