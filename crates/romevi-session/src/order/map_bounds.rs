// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where resources' maps are (protocol 43): the order `mapBounds`.

use crate::entity::MAP_LIMIT;
use serde::{Deserialize, Serialize};

/// The most map boxes the server keeps for all resources together, and a game takes.
pub const MAX_MAP_BOUNDS: usize = 32;

/// One box a resource's map fills: its low corner and its high corner, in metres (east, north,
/// up), each on the map ([`MAP_LIMIT`]) and the low one at or under the high one on every axis.
pub type MapBox = [[f32; 3]; 2];

/// Every box resources' maps fill (protocol 43), the whole list, replacing what the game had;
/// empty: none. Sent to every game in the world when a resource sets, clears or stops with one,
/// and to a game when its player spawns while any is kept. The game does not change its own
/// world for them by itself: what it does with them is the framework's (the game's own rules
/// that end at the edge of its world).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapBounds {
    pub boxes: Vec<MapBox>,
}

impl MapBounds {
    /// The boxes with every one that is not a box on the map left out, at most
    /// [`MAX_MAP_BOUNDS`].
    pub fn checked(&self) -> Vec<MapBox> {
        self.boxes
            .iter()
            .copied()
            .filter(is_box)
            .take(MAX_MAP_BOUNDS)
            .collect()
    }
}

/// Whether `map_box` is a box on the map: finite corners within [`MAP_LIMIT`] of the centre,
/// the low one at or under the high one on every axis.
pub fn is_box(map_box: &MapBox) -> bool {
    let [low, high] = map_box;
    let on_map = |corner: &[f32; 3]| {
        corner
            .iter()
            .all(|value| value.is_finite() && value.abs() <= MAP_LIMIT)
    };
    on_map(low) && on_map(high) && (0..3).all(|axis| low[axis] <= high[axis])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A place far from the game's own world, still on the map.
    const FAR: [f32; 3] = [29_000.0, -29_000.0, 50.0];

    #[test]
    fn only_boxes_on_the_map_are_kept_and_at_most_the_most() {
        let far = [FAR, [29_500.0, -28_500.0, 400.0]];
        let flat = [[1.0, 2.0, 3.0], [1.0, 2.0, 3.0]];
        let upside_down = [[0.0, 0.0, 10.0], [5.0, 5.0, 0.0]];
        let off_map = [[0.0; 3], [MAP_LIMIT + 1.0, 0.0, 0.0]];
        let not_a_number = [[f32::NAN, 0.0, 0.0], [1.0; 3]];
        let told = MapBounds {
            boxes: vec![far, upside_down, flat, off_map, not_a_number],
        };
        assert_eq!(told.checked(), vec![far, flat]);
        let many = MapBounds {
            boxes: vec![far; MAX_MAP_BOUNDS + 3],
        };
        assert_eq!(many.checked().len(), MAX_MAP_BOUNDS);
    }
}
