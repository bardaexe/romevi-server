// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The map parts of the game's own world that resources show or hide (`Map.SetPartShown`; its
//! Lua is `romevi-script`'s `api/map.lua`).
//!
//! A map part is one of the named sections the game ships and shows or keeps hidden (a building's
//! other state, a closed road, an interior's shell), known by its 64-bit key. The server keeps
//! which running resources hold each part and what each wants (`holds::Holds`); the latest holder's
//! wish is ordered (`Order::MapPart`) to every game in the world, and to a game whose player
//! enters the world later. When the last holder resets the part or stops, every game is told to
//! give the part back: each puts it as it was before the server first changed it.
use super::holds::{Full, Outcome};
use super::{Book, Players, book};
use romevi_script::mlua;
use romevi_session::order::{MapPart, Order};
use std::sync::Arc;

/// The most map parts the server keeps for all resources together.
pub(super) const MAX_MAP_PARTS: usize = 1024;

/// What a game is told of `part` after `outcome`; none when nothing changed.
fn order_of(part: u64, outcome: Outcome<bool>) -> Option<Order> {
    let shown = match outcome {
        Outcome::Kept => return None,
        Outcome::Shows(shown) => Some(shown),
        Outcome::GivenBack => None,
    };
    Some(Order::MapPart(MapPart { part, shown }))
}

impl Book {
    /// Every game in the world is told what `outcome` changed of `part`.
    fn tell_map_part(&mut self, part: u64, outcome: Outcome<bool>) {
        if let Some(order) = order_of(part, outcome) {
            self.tell_all(&order);
        }
    }

    /// Resource `resource` shows or hides map part `part`; false when the server keeps
    /// [`MAX_MAP_PARTS`] already.
    pub(super) fn set_map_part(&mut self, resource: &str, part: u64, shown: bool) -> bool {
        match self.map_parts.hold(resource, part, shown, MAX_MAP_PARTS) {
            Err(Full) => false,
            Ok(outcome) => {
                self.tell_map_part(part, outcome);
                true
            }
        }
    }

    /// Resource `resource` lets go of map part `part`; false when it did not hold it.
    pub(super) fn reset_map_part(&mut self, resource: &str, part: u64) -> bool {
        let Some(outcome) = self.map_parts.release(resource, &part) else {
            return false;
        };
        self.tell_map_part(part, outcome);
        true
    }

    /// Whether map part `part` is shown as resources hold it; none when no running resource
    /// holds it.
    pub(super) fn map_part(&self, part: u64) -> Option<bool> {
        self.map_parts.get(&part).copied()
    }

    /// Player `viewer` entered the world: their game is sent every part resources hold.
    pub(super) fn show_map_parts(&mut self, viewer: u64) {
        for (part, shown) in self.map_parts.shown() {
            let shown = Some(shown);
            self.order(viewer, Order::MapPart(MapPart { part, shown }));
        }
    }

    /// Resource `name` stopped: the parts it alone held are given back, and those it held last
    /// show what the holder before it wants.
    pub(super) fn stop_map_parts_of(&mut self, name: &str) {
        for (part, outcome) in self.map_parts.stopped(name) {
            self.tell_map_part(part, outcome);
        }
    }
}

/// A map part's key from a script's integer (the 64-bit key, which Lua holds signed).
fn part_key(value: i64) -> u64 {
    value as u64
}

/// The map parts' primitives of `api/map.lua`, for resource `name`.
pub(super) fn primitives(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "setMapPart",
        lua.create_function(move |_, (part, shown): (i64, bool)| {
            Ok(book(&book_of).set_map_part(&owner, part_key(part), shown))
        })?,
    )?;
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "resetMapPart",
        lua.create_function(move |_, part: i64| {
            Ok(book(&book_of).reset_map_part(&owner, part_key(part)))
        })?,
    )?;
    let book_of = Arc::clone(players);
    primitives.set(
        "mapPart",
        lua.create_function(move |_, part: i64| Ok(book(&book_of).map_part(part_key(part))))?,
    )?;
    Ok(())
}
