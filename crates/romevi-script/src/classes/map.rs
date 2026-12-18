// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The primitives of `Map` (`api/map.lua`): the resource's map files (manifest `maps`) and the
//! placements each returns. A map file is data: it runs with nothing in its environment (no API,
//! no globals) and returns a list of placements; `Map` creates them as the resource's objects.

use crate::runtime::Resource;
use mlua::{Function, Table, Value};
use romevi_session::resource::cache::CachedResource;
use std::collections::BTreeMap;

/// Before the resource's scripts: `P.mapFiles` (the manifest's map files, in its order) and
/// `P.mapPlacements(path)`, then every map file loaded (`P.loadMaps`, from `api/map.lua`).
pub(crate) fn start(
    resource: &Resource,
    bundle: &CachedResource,
    maps: &[String],
) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let primitives = super::primitives(lua)?;
    primitives.set("mapFiles", maps.to_vec())?;
    let owner = bundle.info.name.clone();
    let files: BTreeMap<String, Vec<u8>> = maps
        .iter()
        .filter_map(|path| Some((path.clone(), bundle.files.get(path)?.clone())))
        .collect();
    primitives.set(
        "mapPlacements",
        lua.create_function(move |lua, path: String| {
            let Some(bytes) = files.get(&path) else {
                return Ok((
                    Value::Nil,
                    Some(format!("`{path}` is not one of the manifest's maps")),
                ));
            };
            placements(lua, &owner, &path, bytes)
        })?,
    )?;
    if maps.is_empty() {
        return Ok(());
    }
    let load: Function = primitives.get("loadMaps")?;
    load.call::<()>(())
}

/// What the map file at `path` returns, run with an empty environment; or why it gave nothing.
fn placements(
    lua: &mlua::Lua,
    owner: &str,
    path: &str,
    bytes: &[u8],
) -> mlua::Result<(Value, Option<String>)> {
    let environment: Table = lua.create_table()?;
    let returned = lua
        .load(bytes)
        .set_mode(mlua::ChunkMode::Text)
        .set_name(format!("@{owner}/{path}"))
        .set_environment(environment)
        .call::<Value>(());
    match returned {
        Ok(Value::Table(list)) => Ok((Value::Table(list), None)),
        Ok(other) => Ok((
            Value::Nil,
            Some(format!(
                "it returned {}, not a list of placements",
                other.type_name()
            )),
        )),
        Err(error) => Ok((Value::Nil, Some(crate::failure::message(&error)))),
    }
}
