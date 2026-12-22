// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server keeps of a vehicle for every game to show (protocol 29): its plate, its engine
//! lock and its dirt; and whether it is fireproof (protocol 35).

use crate::app::Hub;
use romevi_script::mlua::{self, Lua, Table};
use romevi_session::entity::{DIRT_STEPS, Kind};
use romevi_session::plate::Plate;
use std::sync::Weak;

use super::super::entity::{GONE, answer, id_of, read, server, set};

/// The plate, the engine lock, the dirt and the fireproofing.
pub(super) fn state(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    plate(lua, table, world)?;
    engine_lock(lua, table, world)?;
    dirt(lua, table, world)?;
    fireproof(lua, table, world)
}

/// `plate(id)`: the plate the server holds, or nil; `setPlate(id, text)` (`vehicle.lua` checked
/// and upper-cased the text; one that is not a plate raises).
fn plate(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "plate",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Vehicle], |entity| {
                let plate = entity.detail.vehicle_detail().plate?;
                Some(plate.as_str().to_owned())
            })
            .flatten())
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setPlate",
        lua.create_function(move |_, (id, text): (i64, String)| {
            let plate = Plate::new(&text)
                .map_err(|_| mlua::Error::runtime(format!("'{text}' is not a plate")))?;
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.set_vehicle_plate(id, plate)))
        })?,
    )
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

/// `fireproof(id)` and `setFireproof(id, on)`.
fn fireproof(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "fireproof",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Vehicle], |entity| {
                entity.detail.vehicle_detail().fireproof
            })
            .unwrap_or(false))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setFireproof",
        lua.create_function(move |_, (id, on): (i64, bool)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.set_vehicle_fireproof(id, on)))
        })?,
    )
}
