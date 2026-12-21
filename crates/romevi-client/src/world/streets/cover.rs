// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! This game's own kept until a copy stands for it. What the game's population made in a cell
//! another game populates, and what the server refused because the shared streets have one there
//! already (a double, the cell full, another game's cell), goes only once a copy of the streets'
//! own of the same lane is made in that cell here, or after [`COPY_WAIT`]: the street does not
//! empty while the other game's copies are still on their way. Then it is queued to go, and a car
//! goes once nothing holds on to it (`super::leaving`).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::entity::{self, EntityId, Kind, status};

use crate::world::registry;

use super::leaving::{Leaving, Need, leave};
use super::state::{Streets, cell_of};
use super::tick::Census;

/// The longest one of this game's own waits for a copy to stand for it: then it goes anyway, so
/// that what one player sees and the others do not stays brief.
pub(super) const COPY_WAIT: Duration = Duration::from_secs(10);

/// What one of the streets' own is, for what may stand for it: a pedestrian, a car that drives,
/// a parked car.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Lane {
    Walking,
    Driving,
    Parked,
}

impl Lane {
    /// The lane of one of `kind` whose state carries `flags` (`status::PARKED` for a parked car).
    pub(super) fn of(kind: Kind, flags: u16) -> Self {
        match kind {
            Kind::Vehicle if flags & status::PARKED != 0 => Self::Parked,
            Kind::Vehicle | Kind::Object => Self::Driving,
            Kind::Ped => Self::Walking,
        }
    }
}

/// One of this game's own waiting for a copy to stand for it.
#[derive(Clone, Debug)]
pub(super) struct Clearing {
    pub(super) guid: u128,
    pub(super) lane: Lane,
    pub(super) since: Instant,
    /// The people in a car, by pool handle and value: they go with it.
    pub(super) riders: Vec<(u32, u128)>,
    /// The server refused it (it stays to be cleared wherever it goes); otherwise it is in a cell
    /// another game populates, and is this game's to propose again once its cell is.
    pub(super) refused: bool,
}

/// The cells where a copy of the streets' own of each lane is made here: `copies` are the places
/// and lanes of those copies.
pub(super) fn covered(
    copies: impl IntoIterator<Item = ([f32; 3], Lane)>,
    size: f32,
) -> BTreeSet<((i32, i32), Lane)> {
    copies
        .into_iter()
        .map(|(place, lane)| (cell_of(place, size), lane))
        .collect()
}

/// The copies of the streets' own among `listed` that are made in this game, with their lanes.
pub(super) fn made_copies(listed: &BTreeMap<EntityId, &entity::Shared>) -> Vec<([f32; 3], Lane)> {
    let made: BTreeSet<EntityId> = registry::read_in_place(BTreeSet::new(), |copies| {
        copies
            .vehicles()
            .chain(copies.peds())
            .map(|(id, _, _)| id)
            .collect()
    });
    listed
        .values()
        .filter(|shared| shared.street && made.contains(&shared.id))
        .map(|shared| {
            (
                shared.body.position,
                Lane::of(shared.kind, shared.body.flags),
            )
        })
        .collect()
}

/// How many of this game's own that waited were deleted since the game started: once a copy
/// stood for them, or once they had waited [`COPY_WAIT`] (or the bucket emptied).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Cleared {
    pub(super) by_copy: u32,
    pub(super) waited: u32,
}

impl Cleared {
    /// Whether the log tells of it now, after `before`: at every power of two of either count,
    /// so that it says enough while a street fills and little later.
    pub(super) fn worth_telling(&self, before: Cleared) -> bool {
        let grew = |now: u32, then: u32| now != then && now.is_power_of_two();
        grew(self.by_copy, before.by_copy) || grew(self.waited, before.waited)
    }
}

/// What becomes of one waiting at a census.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Wait {
    /// It is gone, or back in this game's cells: forgotten.
    Forget,
    /// A copy stands for it, or it waited [`COPY_WAIT`]: it goes (`super::leaving`).
    Delete,
    Keep,
}

/// One waiting since `since`: `gone` the census no longer finds it, `mine` it is in this game's
/// cells, `covered` a copy of its lane is made in its cell.
pub(super) fn wait(
    clearing: &Clearing,
    (gone, mine, covered): (bool, bool, bool),
    now: Instant,
) -> Wait {
    if gone || (mine && !clearing.refused) {
        Wait::Forget
    } else if covered || now.saturating_duration_since(clearing.since) >= COPY_WAIT {
        Wait::Delete
    } else {
        Wait::Keep
    }
}

/// Every one waiting dealt with at a census: forgotten, kept, or queued to go with its riders
/// (`super::leaving`). With `all`, each still there goes now (an empty routing bucket).
pub(super) fn clear(
    streets: &mut Streets,
    census: &Census,
    covered: &BTreeSet<((i32, i32), Lane)>,
    (all, now): (bool, Instant),
) {
    let before = streets.cleared;
    for (handle, clearing) in std::mem::take(&mut streets.clearing) {
        let found = census.find(handle);
        let cell = found.map(|found| cell_of(found.position, streets.size));
        let mine = cell.is_some_and(|cell| streets.cells.contains(&cell));
        let near = cell.is_some_and(|cell| covered.contains(&(cell, clearing.lane)));
        let next = match wait(&clearing, (found.is_none(), mine, near), now) {
            Wait::Keep if all => Wait::Delete,
            next => next,
        };
        match next {
            Wait::Forget => {}
            Wait::Keep => {
                streets.clearing.insert(handle, clearing);
            }
            Wait::Delete => {
                if near {
                    streets.cleared.by_copy = streets.cleared.by_copy.saturating_add(1);
                } else {
                    streets.cleared.waited = streets.cleared.waited.saturating_add(1);
                }
                let kind = match clearing.lane {
                    Lane::Walking => Kind::Ped,
                    Lane::Driving | Lane::Parked => Kind::Vehicle,
                };
                let leaving = Leaving {
                    riders: clearing.riders,
                    ..Leaving::new(clearing.guid, kind, Need::MustGo, now)
                };
                leave(streets, handle, leaving);
            }
        }
    }
    let after = streets.cleared;
    if after.worth_telling(before) {
        tracing::info!(
            "streets: of the game's own in another game's cells or refused as already shared, {} went once a copy stood for them, {} after waiting {} s without one; {} wait now",
            after.by_copy,
            after.waited,
            COPY_WAIT.as_secs(),
            streets.clearing.len()
        );
    }
}

/// Wait for a copy to stand for one of this game's own (and the people in it).
pub(super) fn hold(streets: &mut Streets, handle: u32, clearing: Clearing) {
    streets.clearing.entry(handle).or_insert(clearing);
}
