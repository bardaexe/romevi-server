// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server keeps of a vehicle for every game to show (protocol 29): its plate, its engine
//! lock and its dirt; whether it is fireproof (protocol 36), held in place and
//! invincible (protocol 40).

use crate::app::Hub;
use crate::world::entities::Refusal;
use romevi_script::mlua::{self, Lua, Table};
use romevi_session::entity::{DIRT_STEPS, EntityId, Kind, VehicleDetail};
use romevi_session::plate::Plate;
use std::sync::Weak;

use super::super::entity::{GONE, answer, id_of, read, server, set};

/// The plate, the engine lock, the dirt, the fireproofing, being held and being invincible.
pub(super) fn state(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    plate(lua, table, world)?;
    engine_lock(lua, table, world)?;
    dirt(lua, table, world)?;
    switches(lua, table, world)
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

/// A switch of a vehicle's detail, as the server reads and sets it.
type Read = fn(&VehicleDetail) -> bool;
type Set = fn(&Hub, EntityId, bool) -> Result<(), Refusal>;

/// `fireproof(id)`, `vehicleFrozen(id)`, `vehicleInvincible(id)` and their setters `(id, on)`.
fn switches(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let each: [(&str, Read, &str, Set); 3] = [
        (
            "fireproof",
            |vehicle| vehicle.fireproof,
            "setFireproof",
            Hub::set_vehicle_fireproof,
        ),
        (
            "vehicleFrozen",
            |vehicle| vehicle.frozen,
            "setVehicleFrozen",
            Hub::set_vehicle_frozen,
        ),
        (
            "vehicleInvincible",
            |vehicle| vehicle.invincible,
            "setVehicleInvincible",
            Hub::set_vehicle_invincible,
        ),
    ];
    for (reader, is_on, setter, put) in each {
        let hub = world.clone();
        set(
            lua,
            table,
            reader,
            lua.create_function(move |_, id: i64| {
                Ok(read(&hub, id, &[Kind::Vehicle], |entity| {
                    is_on(&entity.detail.vehicle_detail())
                })
                .unwrap_or(false))
            })?,
        )?;
        let hub = world.clone();
        set(
            lua,
            table,
            setter,
            lua.create_function(move |_, (id, on): (i64, bool)| {
                let Some(id) = id_of(id) else { return Ok(GONE) };
                Ok(answer(put(&*server(&hub)?, id, on)))
            })?,
        )?;
    }
    Ok(())
}
