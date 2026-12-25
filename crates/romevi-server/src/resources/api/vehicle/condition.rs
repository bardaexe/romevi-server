// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A vehicle's broken parts (protocol 34): `condition(id)` and `setCondition(id, doors, tyres,
//! windows)`, each part a bit (`vehicle.lua` makes the lists), and `repair(id)`.

use crate::app::Hub;
use romevi_script::mlua::{self, Lua, Table};
use romevi_session::condition::VehicleCondition;
use romevi_session::entity::Kind;
use std::sync::Weak;

use super::super::entity::{GONE, answer, id_of, read, server, set};

pub(super) fn condition(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "condition",
        lua.create_function(move |_, id: i64| {
            let held = read(&hub, id, &[Kind::Vehicle], |entity| {
                entity.detail.vehicle_detail().condition
            })
            .unwrap_or_default();
            Ok((held.doors_off, held.tyres_burst, held.windows_gone))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setCondition",
        lua.create_function(
            move |_, (id, doors_off, tyres_burst, windows_gone): (i64, u16, u8, u16)| {
                let Some(id) = id_of(id) else { return Ok(GONE) };
                let broken = VehicleCondition {
                    doors_off,
                    tyres_burst,
                    windows_gone,
                    ..VehicleCondition::default()
                };
                Ok(answer(server(&hub)?.set_vehicle_condition(id, broken)))
            },
        )?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "repair",
        lua.create_function(move |_, id: i64| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.repair_vehicle(id)))
        })?,
    )
}
