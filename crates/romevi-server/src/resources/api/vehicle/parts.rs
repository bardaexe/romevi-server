// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Vehicle`'s parts, one by one (`crate::world::rules::vehicles::parts`): `changeParts(id, on, off)`,
//! `allParts(id)` (nil before a game read them), `setLivery(id, layer, part)` (nil for none) and
//! `livery(id, layer)`, the layers counted from 1.
use std::sync::Weak;

use romevi_script::mlua::{self, Lua, Table, Value};

use super::super::entity::{GONE, answer, id_of, server, set};
use super::super::interaction::list;
use crate::app::Hub;

pub(super) fn parts(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    let change = lua.create_function(move |lua, (id, on, off): (i64, Value, Value)| {
        let Some(id) = id_of(id) else { return Ok(GONE) };
        let change = (list(lua, on)?, list(lua, off)?);
        Ok(answer(server(&hub)?.change_vehicle_parts(id, change)))
    })?;
    set(lua, table, "changeParts", change)?;
    let hub = world.clone();
    let all = lua.create_function(move |_, id: i64| {
        let Some(id) = id_of(id) else { return Ok(None) };
        Ok(server(&hub)?.vehicle_parts(id))
    })?;
    set(lua, table, "allParts", all)?;
    let hub = world.clone();
    let set_livery =
        lua.create_function(move |_, (id, layer, part): (i64, usize, Option<u32>)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            let livery = (layer.saturating_sub(1), part);
            Ok(answer(server(&hub)?.set_vehicle_livery(id, livery)))
        })?;
    set(lua, table, "setLivery", set_livery)?;
    let hub = world.clone();
    let livery = lua.create_function(move |_, (id, layer): (i64, usize)| {
        let Some(id) = id_of(id) else { return Ok(None) };
        Ok(server(&hub)?.vehicle_livery(id, layer.saturating_sub(1)))
    })?;
    set(lua, table, "livery", livery)
}
