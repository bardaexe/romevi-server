// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The entity sets of the game's own interiors that resources turned on or off
//! (`interior:SetEntitySet`; its Lua is `romevi-script`'s `api/interior.lua`).
//!
//! An interior is named by a place inside it: every game finds the interior there itself. The
//! server keeps each set a resource changed and orders it (`Order::InteriorSet`) to every game in
//! the world, and to a game whose player enters the world later. When the resource stops, each
//! set it changed is ordered back the other way and forgotten.
use super::{Book, Players, book};
use crate::warn;
use romevi_script::mlua;
use romevi_session::order::{InteriorSet, Order};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The most entity sets the server keeps for all resources together.
pub(super) const MAX_INTERIOR_SETS: usize = 1024;

/// A place rounded to whole centimetres, as a key.
pub(super) type Spot = [i32; 3];
/// Centimetres in a metre, for [`Spot`].
pub(super) const CENTIMETRES: f32 = 100.0;

pub(super) fn spot(at: [f32; 3]) -> Spot {
    at.map(|metres| (metres * CENTIMETRES).round() as i32)
}

/// A set a resource changed.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Changed {
    pub at: [f32; 3],
    pub on: bool,
    pub resource: String,
}

impl Book {
    /// Every game in the world is told.
    pub(super) fn tell_all(&mut self, order: &Order) {
        let games: Vec<u64> = self.spawned.iter().copied().collect();
        for game in games {
            self.order(game, order.clone());
        }
    }

    /// Resource `resource` turns set `set` of the interior at `at` on or off; false when the
    /// server keeps [`MAX_INTERIOR_SETS`] already.
    pub(super) fn set_interior(
        &mut self,
        resource: &str,
        at: [f32; 3],
        set: u32,
        on: bool,
    ) -> bool {
        let key = (spot(at), set);
        if !self.interiors.contains_key(&key) && self.interiors.len() >= MAX_INTERIOR_SETS {
            return false;
        }
        let changed = Changed {
            at,
            on,
            resource: resource.to_owned(),
        };
        self.interiors.insert(key, changed);
        self.tell_all(&Order::InteriorSet(InteriorSet { at, set, on }));
        true
    }

    /// The resource that keeps the most changed sets, and how many.
    pub(super) fn most_interiors(&self) -> Option<(&str, usize)> {
        let mut kept = BTreeMap::<&str, usize>::new();
        for changed in self.interiors.values() {
            *kept.entry(&changed.resource).or_default() += 1;
        }
        kept.into_iter().max_by_key(|(_, sets)| *sets)
    }

    /// Whether set `set` of the interior at `at` is on, as resources set it; none when no
    /// resource changed it.
    pub(super) fn interior_set(&self, at: [f32; 3], set: u32) -> Option<bool> {
        self.interiors
            .get(&(spot(at), set))
            .map(|changed| changed.on)
    }

    /// Player `viewer` entered the world: their game is sent every set resources changed.
    pub(super) fn show_interiors(&mut self, viewer: u64) {
        let orders: Vec<Order> = self
            .interiors
            .iter()
            .map(|((_, set), changed)| {
                Order::InteriorSet(InteriorSet {
                    at: changed.at,
                    set: *set,
                    on: changed.on,
                })
            })
            .collect();
        for order in orders {
            self.order(viewer, order);
        }
    }

    /// Resource `name` stopped: each set it changed goes back the other way.
    pub(super) fn stop_interiors_of(&mut self, name: &str) {
        let keys: Vec<(Spot, u32)> = self
            .interiors
            .iter()
            .filter(|(_, changed)| changed.resource == name)
            .map(|(key, _)| *key)
            .collect();
        for key in keys {
            if let Some(changed) = self.interiors.remove(&key) {
                let order = Order::InteriorSet(InteriorSet {
                    at: changed.at,
                    set: key.1,
                    on: !changed.on,
                });
                self.tell_all(&order);
            }
        }
    }
}

/// The console's line when `refused` is refused a set: who keeps the most of them (`most`).
fn full(refused: &str, most: Option<(&str, usize)>) {
    let (keeper, sets) = most.unwrap_or((refused, 0));
    warn!(
        "resource",
        "{refused}: an interior's entity set was not changed: the server keeps {MAX_INTERIOR_SETS} for all resources together, and {keeper} has {sets} of them"
    );
}

/// The primitives of `api/interior.lua`, for resource `name`.
pub(super) fn primitives(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    // Said once each time the resource runs: a script may ask in a loop.
    let told = Cell::new(false);
    primitives.set(
        "setInteriorSet",
        lua.create_function(move |_, (x, y, z, set, on): (f32, f32, f32, u32, bool)| {
            let mut book = book(&book_of);
            let kept = book.set_interior(&owner, [x, y, z], set, on);
            if !kept && !told.replace(true) {
                full(&owner, book.most_interiors());
            }
            Ok(kept)
        })?,
    )?;
    let book_of = Arc::clone(players);
    primitives.set(
        "interiorSet",
        lua.create_function(move |_, (x, y, z, set): (f32, f32, f32, u32)| {
            Ok(book(&book_of).interior_set([x, y, z], set))
        })?,
    )?;
    Ok(())
}
