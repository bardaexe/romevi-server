// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own scenery objects that resources hide (`Map.HideObject`; its Lua is
//! `romevi-script`'s `api/map.lua`).
//!
//! A scenery object is one the game places itself (a bench, a lamp post, a fence), named the way
//! the game knows it: its model's 64-bit key and its place, kept to whole centimetres. The server
//! keeps which running resources hide each one (`holds::Holds`) and orders the hide
//! (`Order::SceneryHide`) to every game in the world, and to a game whose player enters the
//! world later. When the last resource that hid it shows it again or stops, every game is told
//! to give it back.
use super::holds::{Full, Outcome};
use super::interiors::{CENTIMETRES, Spot, spot};
use super::{Book, Players, book};
use romevi_script::mlua;
use romevi_session::order::{Order, SceneryHide};
use std::sync::Arc;

/// The most scenery objects the server keeps hidden for all resources together.
pub(super) const MAX_SCENERY_HIDES: usize = 1024;

/// A scenery object as the server keeps it: its model's key and its place.
pub(super) type Scenery = (u64, Spot);

/// What a game is told of `scenery` after `outcome`; none when nothing changed.
fn order_of((model, at): Scenery, outcome: Outcome<()>) -> Option<Order> {
    let hidden = match outcome {
        Outcome::Kept => return None,
        Outcome::Shows(()) => true,
        Outcome::GivenBack => false,
    };
    let at = at.map(|centimetres| centimetres as f32 / CENTIMETRES);
    Some(Order::SceneryHide(SceneryHide { model, at, hidden }))
}

impl Book {
    /// Every game in the world is told what `outcome` changed of `scenery`.
    fn tell_scenery(&mut self, scenery: Scenery, outcome: Outcome<()>) {
        if let Some(order) = order_of(scenery, outcome) {
            self.tell_all(&order);
        }
    }

    /// Resource `resource` hides the scenery object of `model` at `at`; false when the server
    /// keeps [`MAX_SCENERY_HIDES`] already.
    pub(super) fn hide_scenery(&mut self, resource: &str, model: u64, at: [f32; 3]) -> bool {
        let scenery = (model, spot(at));
        match self.scenery.hold(resource, scenery, (), MAX_SCENERY_HIDES) {
            Err(Full) => false,
            Ok(outcome) => {
                self.tell_scenery(scenery, outcome);
                true
            }
        }
    }

    /// Resource `resource` shows the scenery object again; false when it had not hidden it.
    pub(super) fn show_scenery(&mut self, resource: &str, model: u64, at: [f32; 3]) -> bool {
        let scenery = (model, spot(at));
        let Some(outcome) = self.scenery.release(resource, &scenery) else {
            return false;
        };
        self.tell_scenery(scenery, outcome);
        true
    }

    /// Whether a running resource hides the scenery object of `model` at `at`.
    pub(super) fn scenery_hidden(&self, model: u64, at: [f32; 3]) -> bool {
        self.scenery.get(&(model, spot(at))).is_some()
    }

    /// Player `viewer` entered the world: their game is sent every object resources hide.
    pub(super) fn show_scenery_hides(&mut self, viewer: u64) {
        for (scenery, ()) in self.scenery.shown() {
            if let Some(order) = order_of(scenery, Outcome::Shows(())) {
                self.order(viewer, order);
            }
        }
    }

    /// Resource `name` stopped: the objects it alone hid are given back.
    pub(super) fn stop_scenery_of(&mut self, name: &str) {
        for (scenery, outcome) in self.scenery.stopped(name) {
            self.tell_scenery(scenery, outcome);
        }
    }
}

/// The scenery primitives of `api/map.lua`, for resource `name`: each takes the model's key (a
/// script's integer, the 64-bit key held signed) and the place.
pub(super) fn primitives(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "hideScenery",
        lua.create_function(move |_, (model, x, y, z): (i64, f32, f32, f32)| {
            Ok(book(&book_of).hide_scenery(&owner, model as u64, [x, y, z]))
        })?,
    )?;
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "showScenery",
        lua.create_function(move |_, (model, x, y, z): (i64, f32, f32, f32)| {
            Ok(book(&book_of).show_scenery(&owner, model as u64, [x, y, z]))
        })?,
    )?;
    let book_of = Arc::clone(players);
    primitives.set(
        "sceneryHidden",
        lua.create_function(move |_, (model, x, y, z): (i64, f32, f32, f32)| {
            Ok(book(&book_of).scenery_hidden(model as u64, [x, y, z]))
        })?,
    )?;
    Ok(())
}
