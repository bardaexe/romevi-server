// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The Rust side of `Resource.GetCaller` (`api/resource.lua`): which resource each thread of a
//! resource runs for. An export's thread runs for the resource that called it, a handler of a
//! resource's own event for the resource that emitted it, a callback another resource passed
//! for the resource that calls it. The mark is the thread's own: it holds after waits, and a
//! thread the callee creates (`Thread.Create`, a timer) has none.
use mlua::{Lua, Table, Thread, Value};

/// The registry's table of each marked thread's calling resource; its keys are weak, so a
/// thread that ended takes its mark with it.
const CALLERS: &str = "romevi.callers";

/// The table of `lua`'s callers, made the first time.
fn callers(lua: &Lua) -> mlua::Result<Table> {
    if let Some(table) = lua.named_registry_value::<Option<Table>>(CALLERS)? {
        return Ok(table);
    }
    let table = lua.create_table()?;
    let weak = lua.create_table()?;
    weak.set("__mode", "k")?;
    table.set_metatable(Some(weak))?;
    lua.set_named_registry_value(CALLERS, &table)?;
    Ok(table)
}

/// `thread` of `lua` runs for resource `caller`.
pub(crate) fn set_caller(lua: &Lua, thread: &Thread, caller: &str) -> mlua::Result<()> {
    callers(lua)?.raw_set(thread, caller)
}

/// `caller` (the calling resource of the running thread, or nil) and `setCaller(name?)`
/// (marks the running thread, or clears its mark; for the resource's own exports).
pub(crate) fn primitives(primitives: &Table, lua: &Lua) -> mlua::Result<()> {
    let table = callers(lua)?;
    let read = table.clone();
    primitives.set(
        "caller",
        lua.create_function(move |lua, ()| read.raw_get::<Value>(lua.current_thread()))?,
    )?;
    primitives.set(
        "setCaller",
        lua.create_function(move |lua, caller: Option<String>| {
            table.raw_set(lua.current_thread(), caller)
        })?,
    )
}
