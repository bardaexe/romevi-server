// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Occluder` (`romevi-script/src/api/occluder.lua`) and of the sight
//! methods of `Entity` and `Player` (`SetAlwaysShown`, `SetHidden`, `SetShownTo`, `SetSeesAll`,
//! `CanSee`): the rules are `crate::world::sight`.
use std::sync::Weak;

use romevi_script::mlua::{self, IntoLuaMulti, Lua, Table};

use crate::app::Hub;
use crate::world::sight::Occluder;

use super::entity::set;

/// A shape as a script gives it: centre, full sides, heading (degrees) and bucket.
type Shape = (f32, f32, f32, f32, f32, f32, f32, Option<i64>);

/// Add the sight primitives to `primitives`, for resource `name`.
pub(super) fn primitives(name: &str, lua: &Lua, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let primitives = romevi_script::primitives(lua)?;
    occluders(name, lua, &primitives, world)?;
    marks(name, lua, &primitives, world)?;
    hiding(name, lua, &primitives, world)?;
    let hub = world.clone();
    set(
        lua,
        &primitives,
        "canSee",
        lua.create_function(move |_, (viewer, target): (i64, i64)| {
            Ok(upgrade(&hub).is_some_and(|hub| hub.can_see(id(viewer), id(target))))
        })?,
    )
}

/// The hub while the server runs.
fn upgrade(world: &Weak<Hub>) -> Option<std::sync::Arc<Hub>> {
    world.upgrade()
}

/// An id from a script's number; 0 (nobody) when it is not one.
fn id(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

/// `Occluder.CreateBox`.
fn creation(name: &str, lua: &Lua, primitives: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let (hub, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        primitives,
        "makeOccluder",
        lua.create_function(move |_, shape: Shape| {
            let (x, y, z, size_x, size_y, size_z, heading, bucket) = shape;
            let Some(hub) = upgrade(&hub) else {
                return Ok((None, Some("gone")));
            };
            let bucket = match bucket.map(u32::try_from) {
                Some(Err(_)) => return Ok((None, Some("shape"))),
                Some(Ok(bucket)) => Some(bucket),
                None => None,
            };
            let occluder = Occluder {
                center: [x, y, z],
                size: [size_x, size_y, size_z],
                heading,
                bucket,
            };
            Ok(match hub.make_occluder(&resource, occluder) {
                Ok(id) => (Some(id), None),
                Err(why) => (None, Some(why)),
            })
        })?,
    )
}

/// `Occluder.Get`, `All` and `occluder:Delete`.
fn occluders(name: &str, lua: &Lua, primitives: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    creation(name, lua, primitives, world)?;
    let (hub, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        primitives,
        "occluderShape",
        lua.create_function(move |lua, id: i64| {
            let found = u32::try_from(id)
                .ok()
                .and_then(|id| upgrade(&hub)?.occluder(&resource, id));
            let Some(occluder) = found else {
                return Ok(mlua::MultiValue::new());
            };
            let [x, y, z] = occluder.center;
            let [size_x, size_y, size_z] = occluder.size;
            (
                x,
                y,
                z,
                size_x,
                size_y,
                size_z,
                occluder.heading,
                occluder.bucket,
            )
                .into_lua_multi(lua)
        })?,
    )?;
    let (hub, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        primitives,
        "occluderIds",
        lua.create_function(move |_, ()| {
            Ok(upgrade(&hub).map_or_else(Vec::new, |hub| hub.occluder_ids(&resource)))
        })?,
    )?;
    let (hub, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        primitives,
        "removeOccluder",
        lua.create_function(move |_, id: i64| {
            Ok(u32::try_from(id)
                .ok()
                .zip(upgrade(&hub))
                .is_some_and(|(id, hub)| hub.remove_occluder(&resource, id)))
        })?,
    )
}

/// Hidden from everyone: `setHidden(id, hidden)` (whether it was done, or `gone` or `limit`) and
/// `hidden(id)`.
fn hiding(name: &str, lua: &Lua, primitives: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let (hub, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        primitives,
        "setHidden",
        lua.create_function(move |_, (subject, hidden): (i64, bool)| {
            let Some(hub) = upgrade(&hub) else {
                return Ok((false, Some("gone")));
            };
            Ok(match hub.set_hidden(&resource, id(subject), hidden) {
                Ok(()) => (true, None),
                Err(why) => (false, Some(why)),
            })
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        primitives,
        "hidden",
        lua.create_function(move |_, subject: i64| {
            Ok(upgrade(&hub).is_some_and(|hub| hub.is_hidden(id(subject))))
        })?,
    )
}

/// The marks: always shown, shown to one viewer or never, sees everything.
fn marks(name: &str, lua: &Lua, primitives: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let (hub, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        primitives,
        "setAlwaysShown",
        lua.create_function(move |_, (subject, shown): (i64, bool)| {
            Ok(
                upgrade(&hub)
                    .is_some_and(|hub| hub.set_always_shown(&resource, id(subject), shown)),
            )
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        primitives,
        "alwaysShown",
        lua.create_function(move |_, subject: i64| {
            Ok(upgrade(&hub).is_some_and(|hub| hub.always_shown(id(subject))))
        })?,
    )?;
    let (hub, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        primitives,
        "setShownTo",
        lua.create_function(
            move |_, (subject, viewer, shown): (i64, i64, Option<bool>)| {
                let pair = (id(viewer), id(subject));
                Ok(upgrade(&hub).is_some_and(|hub| hub.set_shown_to(&resource, pair, shown)))
            },
        )?,
    )?;
    let hub = world.clone();
    set(
        lua,
        primitives,
        "shownTo",
        lua.create_function(move |_, (subject, viewer): (i64, i64)| {
            Ok(upgrade(&hub).and_then(|hub| hub.shown_to(id(viewer), id(subject))))
        })?,
    )?;
    let (hub, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        primitives,
        "setSeesAll",
        lua.create_function(move |_, (viewer, all): (i64, bool)| {
            Ok(upgrade(&hub).is_some_and(|hub| hub.set_sees_all(&resource, id(viewer), all)))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        primitives,
        "seesAll",
        lua.create_function(move |_, viewer: i64| {
            Ok(upgrade(&hub).is_some_and(|hub| hub.sees_all(id(viewer))))
        })?,
    )
}
