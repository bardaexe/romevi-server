// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who populates which cell of which routing bucket, the places resources keep clear of the
//! streets' pedestrians, and what each game was told; how long the streets' own stay when nobody
//! is near.
use std::collections::BTreeMap;
use std::time::Duration;

use romevi_session::PlayerId;
use romevi_session::entity::Kind;
use romevi_session::order::ClearZone;

use crate::world::entities::limits::Limits;
use crate::world::entities::{self, CELL, Happening, Presence};

/// A player's game populates the cells within this (from the player to the cell's nearest
/// point).
pub(crate) const POPULATE_RADIUS: f32 = 160.0;
/// A populator keeps a cell while within this of it.
pub(crate) const KEEP_RADIUS: f32 = 240.0;
/// The streets' own leave this long after nobody was near.
pub(crate) const GRACE: Duration = Duration::from_secs(5);

/// Within this of a player, a ped of the streets' own is still needed: a little past where the
/// views stop showing peds.
const PED_RELEVANT_RADIUS: f32 = 250.0;

/// Within this of a player, one of the streets' own is still needed: a little past where the
/// views stop showing it.
pub(crate) const fn relevant(kind: Kind) -> f32 {
    match kind {
        Kind::Ped => PED_RELEVANT_RADIUS,
        Kind::Vehicle | Kind::Object => entities::RELEVANT_RADIUS,
    }
}

/// What a game was told: its cells, the limits and the revision of the places kept clear.
#[derive(Debug, PartialEq)]
struct Told {
    cells: Vec<(i32, i32)>,
    limits: Limits,
    clear: u64,
}

/// Who populates which cell of which routing bucket, the places kept clear, and what each game
/// was told.
#[derive(Debug, Default)]
pub(crate) struct Cells {
    owners: BTreeMap<(u32, (i32, i32)), PlayerId>,
    told: BTreeMap<PlayerId, Told>,
    /// Every place resources keep clear of the streets' pedestrians, in every routing bucket.
    clear: Vec<ClearZone>,
    /// Counts the changes of `clear`: a game told an older one is told again.
    clear_revision: u64,
}

/// How far `at` is from the nearest point of `cell`, on the ground.
pub(super) fn reach(cell: (i32, i32), at: [f32; 3]) -> f32 {
    let axis = |index: i32, value: f32| {
        let low = index as f32 * CELL;
        (low - value).max(value - (low + CELL)).max(0.0)
    };
    axis(cell.0, at[0]).hypot(axis(cell.1, at[1]))
}

/// The cells within `radius` of `at`.
fn cells_within(at: [f32; 3], radius: f32) -> impl Iterator<Item = (i32, i32)> {
    let low = entities::cell_of([at[0] - radius, at[1] - radius, 0.0]);
    let high = entities::cell_of([at[0] + radius, at[1] + radius, 0.0]);
    (low.0..=high.0)
        .flat_map(move |x| (low.1..=high.1).map(move |y| (x, y)))
        .filter(move |cell| reach(*cell, at) <= radius)
}

impl Cells {
    /// The places kept clear are now `zones`: every game in the world is told them again.
    pub(crate) fn keep_clear(&mut self, zones: Vec<ClearZone>) {
        self.clear = zones;
        self.clear_revision += 1;
    }

    /// Whether any place is kept clear.
    pub(crate) fn keeps_clear(&self) -> bool {
        !self.clear.is_empty()
    }

    /// Whether `at` is in a place kept clear of the streets' pedestrians.
    pub(crate) fn kept_clear(&self, at: [f32; 3]) -> bool {
        self.clear.iter().any(|zone| zone.contains(at))
    }

    /// Who populates `cell` of routing bucket `bucket`.
    pub(crate) fn populator(&self, bucket: u32, cell: (i32, i32)) -> Option<PlayerId> {
        self.owners.get(&(bucket, cell)).copied()
    }

    /// The cells `player` populates.
    #[cfg(test)]
    pub(crate) fn of(&self, player: PlayerId) -> Vec<(i32, i32)> {
        self.owners
            .iter()
            .filter(|(_, owner)| **owner == player)
            .map(|((_, cell), _)| *cell)
            .collect()
    }

    /// Give out the cells for where the players are now, each routing bucket's to its own
    /// players (`limits` in a bucket with population, [`Limits::CLOSED`] in one without): what
    /// each game must be told.
    pub(crate) fn assign(
        &mut self,
        players: &[Presence],
        routing: &crate::world::routing::Routing,
        limits: Limits,
    ) -> Vec<Happening> {
        let limits_in = |bucket: u32| {
            if routing.populated(bucket) {
                limits
            } else {
                Limits::CLOSED
            }
        };
        let active: Vec<(PlayerId, u32, [f32; 3])> = players
            .iter()
            .filter(|p| p.active)
            .filter_map(|p| Some((p.id, routing.bucket_of(p.id), p.position?)))
            .collect();
        self.owners.retain(|(bucket, cell), owner| {
            limits_in(*bucket).populates()
                && active.iter().any(|(id, theirs, at)| {
                    id == owner && theirs == bucket && reach(*cell, *at) <= KEEP_RADIUS
                })
        });
        for (_, bucket, at) in &active {
            if limits_in(*bucket).populates() {
                self.give_out(&active, *bucket, *at);
            }
        }
        let mut cells: BTreeMap<PlayerId, Vec<(i32, i32)>> = BTreeMap::new();
        for ((_, cell), owner) in &self.owners {
            cells.entry(*owner).or_default().push(*cell);
        }
        self.told
            .retain(|player, _| players.iter().any(|p| p.id == *player));
        let mut happenings = Vec::new();
        for presence in players {
            let limits = limits_in(routing.bucket_of(presence.id));
            let mine = cells.remove(&presence.id).unwrap_or_default();
            let telling = Told {
                cells: mine,
                limits,
                clear: self.clear_revision,
            };
            let known = self.told.get(&presence.id);
            if known == Some(&telling) {
                continue;
            }
            // A game is told nothing until it is in the world with the streets shared, its
            // bucket empty or a place kept clear (its own population is its own until then).
            let concerned = limits.on() || limits.closed || !self.clear.is_empty();
            if known.is_none() && (!presence.active || !concerned) {
                continue;
            }
            happenings.push(Happening::Populate {
                player: presence.id,
                cells: telling.cells.clone(),
                limits,
                clear: self.clear.clone(),
            });
            self.told.insert(presence.id, telling);
        }
        happenings
    }

    /// Give each cell around `at` that nobody populates in `bucket` to the bucket's nearest
    /// player (the lower id when as near).
    fn give_out(&mut self, active: &[(PlayerId, u32, [f32; 3])], bucket: u32, at: [f32; 3]) {
        for cell in cells_within(at, POPULATE_RADIUS) {
            if self.owners.contains_key(&(bucket, cell)) {
                continue;
            }
            if let Some((owner, _, _)) = active
                .iter()
                .filter(|(_, theirs, _)| *theirs == bucket)
                .min_by(|a, b| {
                    reach(cell, a.2)
                        .total_cmp(&reach(cell, b.2))
                        .then(a.0.cmp(&b.0))
                })
            {
                self.owners.insert((bucket, cell), *owner);
            }
        }
    }
}
