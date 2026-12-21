// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Emergency vehicles, this game's side (protocol 27, `romevi_session::entity::vehicle_flag`).
//! A shared vehicle's view says whether a resource made it an emergency vehicle; this game sets
//! the game's own "act as if it has its siren on" flag on its copy, and the game's traffic here
//! pulls over or stops for it. No siren, light or horn is needed for that, and none is changed.
//!
//! A copy the game makes again starts without the flag, so it is written on each new copy, and
//! again every [`REWRITE_EVERY`] while the vehicle is one, in case the game cleared it (a
//! hand-over keeps the copy, and the rewrite covers it too). It is taken off only a copy this
//! game wrote it on, once the vehicle is no longer one or leaves this game's view; a copy the game
//! deleted is left alone. When the session ends the cars this game keeps (those the player
//! brought in) are given back without it.
//!
//! The flag is named in the natives table from its hash alone: that traffic gives way to a car
//! with it, and only to that, needs checking in the game.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::entity::{self, EntityId, vehicle_flag};
use serde_json::json;

use crate::game::native;
use crate::game::{Game, entity as handle};

use super::copies::Vehicles;
use super::tick::vehicles_of;

/// How long the flag written on a copy stands before it is written again.
pub(super) const REWRITE_EVERY: Duration = Duration::from_secs(1);

/// The copies this game wrote the flag on: the copy's handle and when, by shared vehicle.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Yielding {
    written: BTreeMap<EntityId, (u128, Instant)>,
}

/// One write of the flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Write {
    /// Set it on this copy.
    On(u128),
    /// Take it off this copy, if the game still has it.
    Off(u128),
}

impl Yielding {
    /// What to write now, `wanted` being each emergency vehicle here with its live copy.
    pub(super) fn plan(&mut self, wanted: &BTreeMap<EntityId, u128>, now: Instant) -> Vec<Write> {
        // A copy written on that is another emergency vehicle's copy now keeps the flag.
        let let_go = |copy: u128| (!wanted.values().any(|other| *other == copy)).then_some(copy);
        let mut writes = Vec::new();
        let gone: Vec<EntityId> = self
            .written
            .keys()
            .filter(|id| !wanted.contains_key(id))
            .copied()
            .collect();
        for id in gone {
            if let Some((copy, _)) = self.written.remove(&id) {
                writes.extend(let_go(copy).map(Write::Off));
            }
        }
        for (id, copy) in wanted {
            match self.written.get(id) {
                Some((written, at))
                    if written == copy && now.saturating_duration_since(*at) < REWRITE_EVERY =>
                {
                    continue;
                }
                // An earlier copy of it: let go of it.
                Some((written, _)) if written != copy => {
                    writes.extend(let_go(*written).map(Write::Off));
                }
                _ => {}
            }
            writes.push(Write::On(*copy));
            self.written.insert(*id, (*copy, now));
        }
        writes
    }

    /// Every copy the flag was written on, forgotten: what to take it off.
    pub(super) fn let_go_all(&mut self) -> Vec<Write> {
        std::mem::take(&mut self.written)
            .into_values()
            .map(|(copy, _)| Write::Off(copy))
            .collect()
    }
}

/// Once a frame: the flag on the copy of each emergency vehicle among `entities`, and off the
/// copies of those that are no longer one or are gone from here.
pub(super) fn keep(game: &Game, vehicles: &mut Vehicles, entities: &[entity::Shared]) {
    let wanted: BTreeMap<EntityId, u128> = vehicles_of(entities)
        .filter(|shared| shared.detail.vehicle_flags() & vehicle_flag::EMERGENCY != 0)
        .filter_map(|shared| {
            let copy = vehicles.copies.get(&shared.id)?.body.live()?;
            Some((shared.id, copy))
        })
        .collect();
    let writes = vehicles.yielding.plan(&wanted, Instant::now());
    write(game, &writes);
}

/// The session ended: the flag off every car this game wrote it on that the game still has.
pub(super) fn let_go_all(game: &Game, vehicles: &mut Vehicles) {
    let writes = vehicles.yielding.let_go_all();
    write(game, &writes);
}

/// Carry out `writes`; a copy the game no longer has is not given to the native.
fn write(game: &Game, writes: &[Write]) {
    for write in writes {
        let (copy, on) = match *write {
            Write::On(copy) => (copy, true),
            Write::Off(copy) => (copy, false),
        };
        if !game.valid(copy) {
            continue;
        }
        game.run(
            native!("SET_VEHICLE_ACT_AS_IF_HAS_SIREN_ON"),
            &[handle(copy), json!(on)],
        );
    }
}
