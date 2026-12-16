// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Object`, `Pickup` and `Door` (`romevi-script/src/api/object.lua`,
//! `pickup.lua`, `door.lua`).

use crate::app::Hub;
use romevi_script::mlua::{self, Lua, Table};
use romevi_session::entity::{Kind, Role, object_flag};
use std::sync::Weak;

use super::entity::{GONE, answer, id_of, read, server, set};

/// Objects, pickups and doors.
pub(super) fn objects(name: &str, lua: &Lua, t: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let w = world.clone();
    set(
        lua,
        t,
        "objectFrozen",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[Kind::Object], |e| {
                e.object()
                    .is_some_and(|o| o.flags & object_flag::FROZEN != 0)
            })
            .unwrap_or(false))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "setObjectFrozen",
        lua.create_function(move |_, (id, on): (i64, bool)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&w)?.set_object_flag(
                id,
                None,
                object_flag::FROZEN,
                on,
            )))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "available",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[Kind::Object], |e| {
                e.object()
                    .is_some_and(|o| o.role == Role::Pickup && o.flags & object_flag::HIDDEN == 0)
            })
            .unwrap_or(false))
        })?,
    )?;
    let (w, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        t,
        "addDoor",
        lua.create_function(
            move |_, (hash, model, x, y, z): (i64, i64, f32, f32, f32)| {
                Ok(answer(
                    server(&w)?
                        .add_door(&resource, hash as u32, model as u64, [x, y, z])
                        .map(|_| ()),
                ))
            },
        )?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "removeDoor",
        lua.create_function(move |_, hash: i64| Ok(server(&w)?.remove_door(hash as u32)))?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "doorLocked",
        lua.create_function(move |_, hash: i64| Ok(server(&w)?.door_locked(hash as u32)))?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "lockDoor",
        lua.create_function(move |_, (hash, locked): (i64, bool)| {
            Ok(answer(server(&w)?.lock_door(hash as u32, locked)))
        })?,
    )?;
    Ok(())
}
