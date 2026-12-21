// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server keeps of a vehicle for every game to show (protocol 28): its engine lock and
//! its dirt.

use crate::app::Hub;
use romevi_script::mlua::{self, Lua, Table};
use romevi_session::entity::{DIRT_STEPS, Kind};
use std::sync::Weak;

use super::super::entity::{GONE, answer, id_of, read, server, set};

/// The engine lock and the dirt.
pub(super) fn state(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    engine_lock(lua, table, world)?;
    dirt(lua, table, world)
}

/// `dirt(id)`: the level the server holds (0.0 to 1.0), or nil; `setDirt(id, level)`.
fn dirt(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "dirt",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Vehicle], |entity| {
                // In double precision, so a step reads as its decimal (0.35, not 0.3499...).
                let steps = entity.detail.vehicle_detail().dirt?;
                Some(f64::from(steps) / f64::from(DIRT_STEPS))
            })
            .flatten())
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setDirt",
        lua.create_function(move |_, (id, level): (i64, f32)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.set_vehicle_dirt(id, level)))
        })?,
    )
}

/// `engineLocked(id)` and `setEngineLocked(id, locked)`.
fn engine_lock(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "engineLocked",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Vehicle], |entity| {
                entity.detail.vehicle_detail().engine_locked
            })
            .unwrap_or(false))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setEngineLocked",
        lua.create_function(move |_, (id, locked): (i64, bool)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.lock_vehicle_engine(id, locked)))
        })?,
    )?;
    Ok(())
}
