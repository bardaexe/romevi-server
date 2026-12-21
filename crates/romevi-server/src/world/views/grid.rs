// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where the players are, by cell: a view is made of the players near its viewer, found by
//! cell, not of every player of the server. A player is filed again with each of their own syncs
//! and wherever the world moves them; one filed in a cell they left a moment ago is only a
//! candidate, measured before it is listed, so the grid never changes what a view lists.
use std::collections::{BTreeMap, BTreeSet};

use romevi_session::PlayerId;

/// The side of a cell, in metres.
pub(crate) const CELL: f32 = 128.0;
/// How far beyond the view's radius players are looked for, in metres: a held pose may be a
/// little behind the place filed.
pub(crate) const SLACK: f32 = 25.0;

type Cell = (i32, i32);

fn cell_of(at: [f32; 3]) -> Cell {
    ((at[0] / CELL).floor() as i32, (at[1] / CELL).floor() as i32)
}

/// The players by cell.
#[derive(Debug, Default)]
pub(crate) struct PlayerGrid {
    cells: BTreeMap<Cell, BTreeSet<PlayerId>>,
    filed: BTreeMap<PlayerId, Cell>,
}

impl PlayerGrid {
    /// File player `id` at `at`, or nowhere (no place, or gone).
    pub(crate) fn file(&mut self, id: PlayerId, at: Option<[f32; 3]>) {
        let cell = at.map(cell_of);
        if self.filed.get(&id).copied() == cell {
            return;
        }
        if let Some(old) = self.filed.remove(&id)
            && let Some(players) = self.cells.get_mut(&old)
        {
            players.remove(&id);
            if players.is_empty() {
                self.cells.remove(&old);
            }
        }
        if let Some(cell) = cell {
            self.cells.entry(cell).or_default().insert(id);
            self.filed.insert(id, cell);
        }
    }

    /// The players filed within `radius` (and [`SLACK`]) of `at`, in id order.
    pub(crate) fn near(&self, at: [f32; 3], radius: f32) -> Vec<PlayerId> {
        let reach = radius + SLACK;
        let low = cell_of([at[0] - reach, at[1] - reach, 0.0]);
        let high = cell_of([at[0] + reach, at[1] + reach, 0.0]);
        let mut near = Vec::new();
        for x in low.0..=high.0 {
            for y in low.1..=high.1 {
                if let Some(players) = self.cells.get(&(x, y)) {
                    near.extend(players.iter().copied());
                }
            }
        }
        near.sort();
        near
    }

    /// How many players are filed.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.filed.len()
    }
}
