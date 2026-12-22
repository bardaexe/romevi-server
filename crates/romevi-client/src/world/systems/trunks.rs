// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `trunk_loot` off: the items the game stocks in cars' trunks are taken away, so no player picks
//! up the game's own goods outside the server's economy. At each census of the game's vehicles
//! (`crate::game::census`), every car not yet seen has its loot table replaced, for good, by the
//! game's empty table (`SCRIPT_OVERRIDE_ENTITY_LOOT_TABLE_PERMANENT`), at most [`MOST_AT_ONCE`]
//! a census. The trunk's prompt and lid stay. Since the change is permanent for that car, turning
//! the switch on again leaves the cars already emptied empty; cars the game makes afterwards are
//! stocked as the game stocks them.
//!
//! The empty table is named by the hash of the word `empty`; that the game has a loot table by
//! that name, that it keeps a car's trunk empty after it, and what a trunk shows then need
//! checking in the game. The log says how many cars were emptied.

use std::collections::BTreeSet;
use std::sync::Mutex;

use romevi_game::pools::{self, Census};
use serde_json::json;

use crate::game::{Game, native};

/// `joaat("empty")`: the game's loot table with nothing in it.
pub(super) const EMPTY_LOOT: u32 = 0xBBD5_7BED;

/// Cars emptied at one census; the rest wait for the next.
pub(super) const MOST_AT_ONCE: usize = 32;

/// The cars of the game's pool emptied already, by pool handle (a slot and its generation), and
/// how many cars were emptied in all.
#[derive(Default)]
pub(super) struct Emptied {
    pub(super) cars: BTreeSet<u32>,
    pub(super) count: u32,
}

static EMPTIED: Mutex<Option<Emptied>> = Mutex::new(None);

/// The cars among `census` (pool handles) not in `done`, at most [`MOST_AT_ONCE`], now in it;
/// `done` keeps only cars still in the census.
pub(super) fn fresh(done: &mut BTreeSet<u32>, census: &[u32]) -> Vec<u32> {
    let present: BTreeSet<u32> = census.iter().copied().collect();
    done.retain(|car| present.contains(car));
    let new: Vec<u32> = census
        .iter()
        .copied()
        .filter(|car| !done.contains(car))
        .take(MOST_AT_ONCE)
        .collect();
    done.extend(&new);
    new
}

/// Once a census of the game's vehicles: with `on` false (`trunk_loot` off), the new cars'
/// trunks are emptied; on, nothing is done and the cars seen are forgotten.
pub(super) fn tick(game: &Game, on: bool, vehicles: &Census) {
    let Ok(mut guard) = EMPTIED.lock() else {
        return;
    };
    let emptied = guard.get_or_insert_with(Emptied::default);
    if on {
        emptied.cars.clear();
        return;
    }
    let handles: Vec<u32> = vehicles.found.iter().map(|found| found.handle).collect();
    for handle in fresh(&mut emptied.cars, &handles) {
        let Some(found) = vehicles.by_handle(handle) else {
            continue;
        };
        // SAFETY: from the frame's census step, inside the framework's script scope on the
        // game's main thread; `found` is live (this census found it).
        let value = unsafe {
            romevi_game::hooks::entity_value(game.image(), found.address, pools::VEHICLE)
        };
        let Some(value) = value else {
            continue;
        };
        game.run(
            native!("SCRIPT_OVERRIDE_ENTITY_LOOT_TABLE_PERMANENT"),
            &[crate::game::entity(value), json!(EMPTY_LOOT)],
        );
        emptied.count += 1;
        if emptied.count.is_power_of_two() {
            tracing::info!(
                "systems: trunk loot emptied in {} cars (trunk_loot off)",
                emptied.count
            );
        }
    }
}

/// The session ended: the next server says again what it wants.
pub(super) fn clear() {
    if let Ok(mut guard) = EMPTIED.lock() {
        *guard = None;
    }
}
