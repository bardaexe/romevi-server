// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Streets` (`romevi-script/src/api/streets.lua`): a model kept out of
//! the shared streets, or let in again (`P.streetModel`), and the places kept clear of their
//! pedestrians (`P.streetClear`, `P.streetClearZones`). Its hooks are fired by `api/player.rs`.

use crate::app::Hub;
use crate::world::rules::street_clear::ClearRefusal;
use romevi_script::mlua::{self, LuaSerdeExt};
use romevi_session::order::ClearZone;
use std::sync::Weak;

use super::entity::server;

/// Add `P.streetModel`, `P.streetClear` and `P.streetClearZones` to resource `name`'s
/// primitives.
pub(in crate::resources) fn primitives(
    name: &str,
    lua: &mlua::Lua,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    let table = romevi_script::primitives(lua)?;
    let (server, owner) = (world.cloned(), name.to_owned());
    table.set(
        "streetModel",
        lua.create_function(move |_, (model, allowed): (i64, bool)| {
            if let Some(shared) = server.as_ref().and_then(Weak::upgrade) {
                shared.set_street_model_allowed(&owner, Some(model as u64), allowed);
            }
            Ok(true)
        })?,
    )?;
    if let Some(world) = world {
        clear_zones(name, lua, &table, world)?;
    }
    Ok(())
}

/// `P.streetClear(name, zone?)`: keeps a place clear (`zone` a table with its `shape`) or takes
/// it back (nil). Whether the name had one, or nil and `'shape'` or `'full'`.
/// `P.streetClearZones()`: the resource's places by name, as the wire has them.
fn clear_zones(
    name: &str,
    lua: &mlua::Lua,
    table: &mlua::Table,
    world: &Weak<Hub>,
) -> mlua::Result<()> {
    let (hub, owner) = (world.clone(), name.to_owned());
    table.set(
        "streetClear",
        lua.create_function(move |lua, (name, zone): (String, mlua::Value)| {
            let zone: Option<ClearZone> = match zone {
                mlua::Value::Nil => None,
                zone => Some(lua.from_value(zone)?),
            };
            Ok(match server(&hub)?.set_street_clear(&owner, &name, zone) {
                Ok(had) => (Some(had), None),
                Err(ClearRefusal::Shape) => (None, Some("shape")),
                Err(ClearRefusal::Full) => (None, Some("full")),
            })
        })?,
    )?;
    let (hub, owner) = (world.clone(), name.to_owned());
    table.set(
        "streetClearZones",
        lua.create_function(move |lua, ()| {
            let zones = lua.create_table()?;
            for (name, zone) in server(&hub)?.street_clear_zones(&owner) {
                zones.set(name, lua.to_value(&zone)?)?;
            }
            Ok(zones)
        })?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
