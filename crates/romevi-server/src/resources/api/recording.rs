// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Recording` (`romevi-script/src/api/recording.lua`): the resource's
//! recordings on the server (`store::recordings`) and how far one under way got
//! (`resources::recordings`). Each primitive gives true and its result, or false and why; the
//! class raises with it.

use crate::resources::recordings::{Shared, lock};
use crate::store::recordings::{Codec, Info, Shelf};
use romevi_script::{
    Runtime,
    mlua::{self, IntoLuaMulti, Lua},
};

/// The most bytes one read gives (`Recording.Read`).
const MOST_READ: usize = 1024 * 1024;

/// Gives every resource the runtime starts the recordings' primitives, on `shared`.
pub(in crate::resources) fn install(runtime: &mut Runtime, shared: Shared) {
    runtime.also_configure(move |name, lua| primitives(lua, name, &shared));
}

/// Runs `work` on the table for `resource`, as a primitive answers.
fn answer<T: IntoLuaMulti>(
    lua: &Lua,
    shared: &Shared,
    work: impl FnOnce(&mut crate::resources::recordings::Table) -> anyhow::Result<T>,
) -> mlua::Result<mlua::MultiValue> {
    let done = work(&mut lock(shared));
    answered(lua, done)
}

/// Runs `work` on the files alone, as a primitive answers: the games' recordings come in meanwhile, as the
/// table is not held.
fn answer_from_files<T: IntoLuaMulti>(
    lua: &Lua,
    shared: &Shared,
    work: impl FnOnce(&Shelf) -> anyhow::Result<T>,
) -> mlua::Result<mlua::MultiValue> {
    let shelf = lock(shared).shelf().clone();
    answered(lua, work(&shelf))
}

fn answered<T: IntoLuaMulti>(lua: &Lua, done: anyhow::Result<T>) -> mlua::Result<mlua::MultiValue> {
    match done.map_err(|why| format!("{why:#}")) {
        Ok(value) => (true, value).into_lua_multi(lua),
        Err(why) => (false, why).into_lua_multi(lua),
    }
}

/// A recording as the scripts see it (`RecordingFile`).
pub(in crate::resources) fn file_table(lua: &Lua, info: &Info) -> mlua::Result<mlua::Table> {
    let entry = lua.create_table()?;
    entry.set("name", info.name.as_str())?;
    entry.set("kind", info.format.word())?;
    entry.set("bytes", info.bytes)?;
    entry.set("seconds", info.seconds)?;
    entry.set("codec", info.codec.map(|codec| codec.word()))?;
    Ok(entry)
}

/// Adds `P.recordingsList`, `P.recordingsInfo`, `P.recordingsRead`, `P.recordingsDelete`,
/// `P.recordingsUsage` and `P.recordingProgress` for resource `resource`.
fn primitives(lua: &Lua, resource: &str, shared: &Shared) -> mlua::Result<()> {
    let table = romevi_script::primitives(lua)?;
    let (owner, kept) = (resource.to_owned(), shared.clone());
    table.set(
        "recordingsList",
        lua.create_function(move |lua, ()| {
            answer_from_files(lua, &kept, |shelf| {
                let list = lua.create_table()?;
                for info in shelf.list(&owner)? {
                    list.push(file_table(lua, &info)?)?;
                }
                Ok(list)
            })
        })?,
    )?;
    let (owner, kept) = (resource.to_owned(), shared.clone());
    table.set(
        "recordingsInfo",
        lua.create_function(move |lua, name: String| {
            answer_from_files(lua, &kept, |shelf| match shelf.info(&owner, &name)? {
                Some(info) => Ok(mlua::Value::Table(file_table(lua, &info)?)),
                None => Ok(mlua::Value::Nil),
            })
        })?,
    )?;
    let (owner, kept) = (resource.to_owned(), shared.clone());
    table.set(
        "recordingsRead",
        lua.create_function(move |lua, (name, offset, length): (String, u64, usize)| {
            answer_from_files(lua, &kept, |shelf| {
                let bytes = shelf.read(&owner, &name, offset, length.min(MOST_READ))?;
                Ok(lua.create_string(bytes)?)
            })
        })?,
    )?;
    let (owner, kept) = (resource.to_owned(), shared.clone());
    table.set(
        "recordingsDelete",
        lua.create_function(move |lua, name: String| {
            answer(lua, &kept, |table| {
                if table.under_way(&owner, &name) {
                    anyhow::bail!("`{name}` is being recorded: stop it first");
                }
                table.delete(&owner, &name)
            })
        })?,
    )?;
    more(lua, &table, resource, shared)
}

/// Adds `P.recordingsUsage` and `P.recordingProgress`.
fn more(lua: &Lua, table: &mlua::Table, resource: &str, shared: &Shared) -> mlua::Result<()> {
    let (owner, kept) = (resource.to_owned(), shared.clone());
    table.set(
        "recordingsUsage",
        lua.create_function(move |lua, ()| {
            answer(lua, &kept, |table| {
                let usage = lua.create_table()?;
                usage.set(
                    "bytes",
                    table.shelf().used().get(&owner).copied().unwrap_or(0),
                )?;
                usage.set("allowed", table.limits().resource)?;
                Ok(usage)
            })
        })?,
    )?;
    let (owner, kept) = (resource.to_owned(), shared.clone());
    table.set(
        "recordingProgress",
        lua.create_function(move |lua, id: u64| {
            let progress = lock(&kept).progress(&owner, id);
            match progress {
                Some((bytes, seconds, codec)) => {
                    let codec = codec.map(|codec| Codec::of_screen(codec).word());
                    (true, bytes, seconds, codec).into_lua_multi(lua)
                }
                None => (true, mlua::Value::Nil).into_lua_multi(lua),
            }
        })?,
    )?;
    Ok(())
}
