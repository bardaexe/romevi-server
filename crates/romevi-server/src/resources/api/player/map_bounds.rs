// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where resources' maps are (`Map.SetBounds`; its Lua is `romevi-script`'s `api/map.lua`).
//!
//! A resource whose map lies outside the game's own world says which box it fills: one box per
//! resource, set again to replace it. The server keeps them by resource and tells every game in
//! the world the whole list (`Order::MapBounds`) when one changes, and a game whose player
//! enters the world later while any is kept. A resource's box goes when it stops. No rule of the
//! server reads them: every place the server takes is bound by the map's one limit
//! (`romevi_session::entity::MAP_LIMIT`) as before; the boxes are for the games.
use super::{Book, Players, book};
use romevi_script::mlua;
use romevi_session::order::{MAX_MAP_BOUNDS, MapBounds, MapBox, Order, is_box};
use std::sync::Arc;

impl Book {
    /// Every box kept, in the resources' order by name.
    pub(super) fn map_boxes(&self) -> Vec<MapBox> {
        self.map_bounds.values().copied().collect()
    }

    /// Every game in the world is told the whole list.
    fn tell_map_bounds(&mut self) {
        let order = Order::MapBounds(MapBounds {
            boxes: self.map_boxes(),
        });
        self.tell_all(&order);
    }

    /// Resource `resource`'s map fills `map_box`, in place of the box it had; false when the
    /// server keeps [`MAX_MAP_BOUNDS`] boxes of other resources already. `map_box` was checked.
    pub(super) fn set_map_bounds(&mut self, resource: &str, map_box: MapBox) -> bool {
        let had = self.map_bounds.get(resource).copied();
        if had.is_none() && self.map_bounds.len() >= MAX_MAP_BOUNDS {
            return false;
        }
        self.map_bounds.insert(resource.to_owned(), map_box);
        if had != Some(map_box) {
            self.tell_map_bounds();
        }
        true
    }

    /// Resource `resource` no longer says where its map is; false when it had not said.
    pub(super) fn clear_map_bounds(&mut self, resource: &str) -> bool {
        if self.map_bounds.remove(resource).is_none() {
            return false;
        }
        self.tell_map_bounds();
        true
    }

    /// The box resource `resource`'s map fills; none when it did not say.
    pub(super) fn map_bounds_of(&self, resource: &str) -> Option<MapBox> {
        self.map_bounds.get(resource).copied()
    }

    /// Player `viewer` entered the world: their game is told the boxes, when any is kept.
    pub(super) fn show_map_bounds(&mut self, viewer: u64) {
        if !self.map_bounds.is_empty() {
            let boxes = self.map_boxes();
            self.order(viewer, Order::MapBounds(MapBounds { boxes }));
        }
    }

    /// Resource `name` stopped: its box goes.
    pub(super) fn stop_map_bounds_of(&mut self, name: &str) {
        self.clear_map_bounds(name);
    }
}

/// A box as a script reads it: the low corner's x, y and z, then the high corner's.
fn corners([low, high]: MapBox) -> [f32; 6] {
    [low[0], low[1], low[2], high[0], high[1], high[2]]
}

/// The map bounds' primitives of `api/map.lua`, for resource `name`.
pub(super) fn primitives(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "setMapBounds",
        lua.create_function(move |_, (low, high): ([f32; 3], [f32; 3])| {
            let map_box = [low, high];
            if !is_box(&map_box) {
                return Err(mlua::Error::runtime("not a box on the map"));
            }
            Ok(book(&book_of).set_map_bounds(&owner, map_box))
        })?,
    )?;
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "clearMapBounds",
        lua.create_function(move |_, ()| Ok(book(&book_of).clear_map_bounds(&owner)))?,
    )?;
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "mapBounds",
        lua.create_function(move |_, ()| Ok(book(&book_of).map_bounds_of(&owner).map(corners)))?,
    )?;
    let book_of = Arc::clone(players);
    primitives.set(
        "allMapBounds",
        lua.create_function(move |lua, ()| {
            let all: Vec<(String, MapBox)> = book(&book_of)
                .map_bounds
                .iter()
                .map(|(resource, map_box)| (resource.clone(), *map_box))
                .collect();
            let list = lua.create_table()?;
            for (resource, map_box) in all {
                let entry = lua.create_table()?;
                entry.set("resource", resource)?;
                entry.set("corners", corners(map_box))?;
                list.push(entry)?;
            }
            Ok(list)
        })?,
    )?;
    Ok(())
}
