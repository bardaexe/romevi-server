// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Places every game keeps free of the game's own pedestrians (protocol 42, since its second
//! release): the field `clear` of the order `streets`.
//!
//! A game that does not know the field never reads it; a server that does not know it leaves
//! it out, and a `streets` order without it keeps the bytes it had.

use crate::entity::MAP_LIMIT;
use serde::{Deserialize, Serialize};

/// The most places kept clear the server keeps for all resources together, and a game takes.
pub const MAX_CLEAR_ZONES: usize = 64;

/// The widest a round place kept clear may be: its radius, in metres.
pub const MAX_CLEAR_RADIUS: f32 = 500.0;

/// The longest a side of a box kept clear may be, in metres.
pub const MAX_CLEAR_SIDE: f32 = 1000.0;

/// One place kept clear, in metres (east, north, up) of the game's world.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "camelCase")]
pub enum ClearZone {
    /// A circle over the ground round `center`; with `floor` or `ceiling` only what stands at or
    /// above the floor and at or under the ceiling is in it.
    Round {
        center: [f32; 3],
        radius: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        floor: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ceiling: Option<f32>,
    },
    /// A box from its low corner to its high corner.
    Box { low: [f32; 3], high: [f32; 3] },
}

impl ClearZone {
    /// Whether this is a place that can be kept clear: every number finite and on the map
    /// ([`MAP_LIMIT`]), its size above 0 and at most [`MAX_CLEAR_RADIUS`] or [`MAX_CLEAR_SIDE`],
    /// the low corner under the high one and the floor at or under the ceiling.
    pub fn is_zone(&self) -> bool {
        match *self {
            Self::Round {
                center,
                radius,
                floor,
                ceiling,
            } => {
                let heights = [floor, ceiling].into_iter().flatten();
                on_map(&center)
                    && heights.clone().all(on_map_value)
                    && radius.is_finite()
                    && radius > 0.0
                    && radius <= MAX_CLEAR_RADIUS
                    && floor.zip(ceiling).is_none_or(|(low, high)| low <= high)
            }
            Self::Box { low, high } => {
                on_map(&low)
                    && on_map(&high)
                    && (0..3).all(|axis| {
                        let side = high[axis] - low[axis];
                        side > 0.0 && side <= MAX_CLEAR_SIDE
                    })
            }
        }
    }

    /// Whether `position` is in this place; its edges count as inside.
    pub fn contains(&self, position: [f32; 3]) -> bool {
        match *self {
            Self::Round {
                center,
                radius,
                floor,
                ceiling,
            } => {
                let east = position[0] - center[0];
                let north = position[1] - center[1];
                east * east + north * north <= radius * radius
                    && floor.is_none_or(|floor| position[2] >= floor)
                    && ceiling.is_none_or(|ceiling| position[2] <= ceiling)
            }
            Self::Box { low, high } => {
                (0..3).all(|axis| low[axis] <= position[axis] && position[axis] <= high[axis])
            }
        }
    }
}

/// The places with every one that is not a place that can be kept clear left out, at most
/// [`MAX_CLEAR_ZONES`].
pub fn checked(zones: &[ClearZone]) -> Vec<ClearZone> {
    zones
        .iter()
        .copied()
        .filter(ClearZone::is_zone)
        .take(MAX_CLEAR_ZONES)
        .collect()
}

/// Whether every coordinate of `point` is finite and on the map.
fn on_map(point: &[f32; 3]) -> bool {
    point.iter().copied().all(on_map_value)
}

/// Whether `value` is finite and within [`MAP_LIMIT`] of the map's centre.
fn on_map_value(value: f32) -> bool {
    value.is_finite() && value.abs() <= MAP_LIMIT
}
