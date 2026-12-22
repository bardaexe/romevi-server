// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Door` (`romevi-script/src/api/door.lua`): the doors resources add,
//! their locks, and how far they are held open.

use crate::app::Hub;
use romevi_script::mlua::{self, Lua, Table};
use std::sync::Weak;
use std::time::Duration;

use super::entity::{answer, server, set};

/// `Door`'s primitives: a door added by resource `name`, removed, read and locked.
pub(super) fn doors(name: &str, lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let (hub, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        table,
        "addDoor",
        lua.create_function(
            move |_, (hash, model, x, y, z): (i64, i64, f32, f32, f32)| {
                Ok(answer(
                    server(&hub)?
                        .add_door(&resource, hash as u32, model as u64, [x, y, z])
                        .map(|_| ()),
                ))
            },
        )?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "removeDoor",
        lua.create_function(move |_, hash: i64| Ok(server(&hub)?.remove_door(hash as u32)))?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "doorLocked",
        lua.create_function(move |_, hash: i64| Ok(server(&hub)?.door_locked(hash as u32)))?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "lockDoor",
        lua.create_function(move |_, (hash, locked): (i64, bool)| {
            Ok(answer(server(&hub)?.lock_door(hash as u32, locked)))
        })?,
    )?;
    holds(lua, table, world)
}

/// `doorHeld(hash)`, the percent it is held open or nil, and `holdDoor(hash, percent, ms)`: no
/// percent, it is not held any more; no milliseconds, as the game moves it.
fn holds(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "doorHeld",
        lua.create_function(move |_, hash: i64| Ok(server(&hub)?.door_held(hash as u32)))?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "holdDoor",
        lua.create_function(
            move |_, (hash, open, lasts): (i64, Option<i8>, Option<u64>)| {
                let lasts = lasts.map(Duration::from_millis);
                Ok(answer(server(&hub)?.hold_door(hash as u32, open, lasts)))
            },
        )?,
    )
}
