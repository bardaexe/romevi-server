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
use romevi_script::mlua;
use romevi_session::order::{InteriorSet, Order};
use std::sync::Arc;

/// The most entity sets the server keeps for all resources together.
pub(super) const MAX_INTERIOR_SETS: usize = 1024;
/// The most of them one resource keeps: one resource cannot take every place.
pub(super) const MAX_INTERIOR_SETS_PER_RESOURCE: usize = MAX_INTERIOR_SETS / 2;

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

    /// Resource `resource` turns set `set` of the interior at `at` on or off; false for a set
    /// it does not keep yet when the server keeps [`MAX_INTERIOR_SETS`] already, or this
    /// resource [`MAX_INTERIOR_SETS_PER_RESOURCE`].
    pub(super) fn set_interior(
        &mut self,
        resource: &str,
        at: [f32; 3],
        set: u32,
        on: bool,
    ) -> bool {
        let key = (spot(at), set);
        if self.interior_refused(resource, key) {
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

    /// Whether a change of `key` by `resource` is refused: a set it does not keep yet, past
    /// either limit. Another resource's set it takes over counts as a new one of its own.
    fn interior_refused(&self, resource: &str, key: (Spot, u32)) -> bool {
        let kept_by = |changed: &Changed| changed.resource == resource;
        if self.interiors.get(&key).is_some_and(kept_by) {
            return false;
        }
        let held = self.interiors.values().filter(|changed| kept_by(changed));
        (!self.interiors.contains_key(&key) && self.interiors.len() >= MAX_INTERIOR_SETS)
            || held.count() >= MAX_INTERIOR_SETS_PER_RESOURCE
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

/// The primitives of `api/interior.lua`, for resource `name`.
pub(super) fn primitives(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "setInteriorSet",
        lua.create_function(move |_, (x, y, z, set, on): (f32, f32, f32, u32, bool)| {
            Ok(book(&book_of).set_interior(&owner, [x, y, z], set, on))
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
