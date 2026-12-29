// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Files` (`romevi-script/src/api/files.lua`): a resource's own files in
//! its folder of the server's data folder (`store::files`), within the owner's `files_*`
//! settings as they are when each call is made. Each primitive gives true and its result, or
//! false and why; the group raises with it.

use crate::store::files::{Area, Limits, limits};
use romevi_script::{
    Convars, Runtime,
    mlua::{self, IntoLuaMulti},
};
use std::path::PathBuf;

/// The folder in the server's data folder (`db/`) that holds every resource's files.
pub(crate) const FOLDER: &str = crate::store::backups::FILES_FOLDER;

/// Gives every resource the runtime starts the `Files` primitives, on its folder of `base`.
pub(in crate::resources) fn install(runtime: &mut Runtime, base: PathBuf) {
    let convars = runtime.convars();
    runtime.also_configure(move |name, lua| primitives(lua, Place::new(&base, name), &convars));
}

/// Where a resource's files are, or why it has none (a name no folder can have).
#[derive(Clone)]
struct Place(Result<Area, String>);

impl Place {
    fn new(base: &std::path::Path, resource: &str) -> Self {
        Self(Area::new(base, resource).map_err(|why| why.to_string()))
    }

    /// Runs `work` on the area with the limits set now, as a primitive answers.
    fn run<T: IntoLuaMulti>(
        &self,
        lua: &mlua::Lua,
        convars: &Convars,
        work: impl FnOnce(&Area, &Limits) -> anyhow::Result<T>,
    ) -> mlua::Result<mlua::MultiValue> {
        let set = convars
            .read()
            .map_err(|why| mlua::Error::runtime(why.to_string()))?;
        let limits = limits(&set);
        drop(set);
        let done = match &self.0 {
            Ok(area) => work(area, &limits).map_err(|why| format!("{why:#}")),
            Err(why) => Err(why.clone()),
        };
        match done {
            Ok(value) => (true, value).into_lua_multi(lua),
            Err(why) => (false, why).into_lua_multi(lua),
        }
    }
}

/// Adds `P.filesRead`, `P.filesWrite`, `P.filesList`, `P.filesDelete` and `P.filesExists`.
fn primitives(lua: &mlua::Lua, place: Place, convars: &Convars) -> mlua::Result<()> {
    let table = romevi_script::primitives(lua)?;
    let (kept, settings) = (place.clone(), convars.clone());
    table.set(
        "filesRead",
        lua.create_function(move |lua, name: String| {
            kept.run(lua, &settings, |area, limits| {
                Ok(match area.read(&name, limits)? {
                    Some(bytes) => mlua::Value::String(lua.create_string(bytes)?),
                    None => mlua::Value::Nil,
                })
            })
        })?,
    )?;
    let (kept, settings) = (place.clone(), convars.clone());
    table.set(
        "filesWrite",
        lua.create_function(move |lua, (name, bytes): (String, mlua::String)| {
            kept.run(lua, &settings, |area, limits| {
                area.write(&name, &bytes.as_bytes(), limits)
            })
        })?,
    )?;
    let (kept, settings) = (place.clone(), convars.clone());
    table.set(
        "filesList",
        lua.create_function(move |lua, folder: Option<String>| {
            kept.run(lua, &settings, |area, limits| {
                let list = lua.create_table()?;
                for file in area.list(folder.as_deref(), limits)? {
                    let entry = lua.create_table()?;
                    entry.set("name", file.name)?;
                    entry.set("size", file.size)?;
                    list.push(entry)?;
                }
                Ok(list)
            })
        })?,
    )?;
    let (kept, settings) = (place.clone(), convars.clone());
    table.set(
        "filesDelete",
        lua.create_function(move |lua, name: String| {
            kept.run(lua, &settings, |area, _| area.delete(&name))
        })?,
    )?;
    let settings = convars.clone();
    table.set(
        "filesExists",
        lua.create_function(move |lua, name: String| {
            place.run(lua, &settings, |area, _| area.exists(&name))
        })?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
