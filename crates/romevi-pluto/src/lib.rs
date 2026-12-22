// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pluto, built from the vendored sources and linked for mlua (its `external` way: this crate
//! compiles and links the interpreter, mlua's bindings call it), and the calls mlua has no
//! name for. The only `unsafe` of the script runtime is here, so `romevi-script` forbids it.
use std::os::raw::c_int;

/// The Pluto release the vendored sources are (`pluto/UPSTREAM.md`).
pub const PLUTO_VERSION: &str = "0.14.0";

unsafe extern "C-unwind" {
    fn romevi_pluto_set_compatible(state: *mut mlua::lua_State, compatible: c_int);
    fn romevi_pluto_cpp_blocks() -> i64;
    fn romevi_pluto_set_contains(search: Contains);
    fn romevi_pluto_count_loops(state: *mut mlua::lua_State);
}

/// How the shim calls [`contains`].
type Contains = unsafe extern "C" fn(*const u8, usize, *const u8, usize) -> bool;

/// From now on the operator `in` on two strings searches in time linear in their lengths
/// (`patches/in-operator.patch`). Called before a state is made; again does no harm.
pub fn search_in_linear_time() {
    // SAFETY: stores the address of a function that lives as long as the program.
    unsafe { romevi_pluto_set_contains(contains) }
}

/// Whether `wanted` is in `text`, for the operator `in`.
///
/// # Safety
/// Each pointer is to that many readable bytes: Pluto gives two strings of the running state.
unsafe extern "C" fn contains(
    text: *const u8,
    length: usize,
    wanted: *const u8,
    wanted_length: usize,
) -> bool {
    // SAFETY: the caller's promise above; the strings are on the stack of the running state, so
    // they stay for the call, and neither pointer is null (Pluto's strings end in a zero).
    let (text, wanted) = unsafe {
        (
            std::slice::from_raw_parts(text, length),
            std::slice::from_raw_parts(wanted, wanted_length),
        )
    };
    memchr::memmem::find(text, wanted).is_some()
}

/// Whether Pluto's new keywords are plain names in this state (Pluto's compatible mode). It
/// holds for everything the state compiles afterwards.
pub fn set_compatible(lua: &mlua::Lua, compatible: bool) -> mlua::Result<()> {
    // SAFETY: the callback gets the state's main `lua_State`, alive for the call, and only sets
    // a flag of its global state; it neither raises nor touches the stack.
    unsafe {
        lua.exec_raw::<()>((), |state| {
            romevi_pluto_set_compatible(state, c_int::from(compatible))
        })
    }
}

/// Put library functions that loop as far as an argument says (`table.move`, `insert`, `string.rep`
/// and others: the shim's `counted`) behind a count: `charge` is called with the instructions a
/// long loop is worth and raises when the limit is reached. `own` holds, by name, the functions
/// that work on a table with a `__len` of its own. `setmetatable` stops taking a `__gc`, which would
/// run with the instruction hook off.
pub fn count_loops(lua: &mlua::Lua, charge: mlua::Function, own: mlua::Table) -> mlua::Result<()> {
    // SAFETY: the callback runs protected, on the state's stack with exactly the two arguments
    // it names; it only reads and sets fields of the state's globals.
    unsafe { lua.exec_raw::<()>((charge, own), |state| romevi_pluto_count_loops(state)) }
}

/// How many blocks Pluto's C++ code holds right now, outside the state's memory limit.
pub fn cpp_heap_blocks() -> i64 {
    // SAFETY: reads an atomic counter; no argument, no state.
    unsafe { romevi_pluto_cpp_blocks() }
}

#[cfg(test)]
mod tests;
