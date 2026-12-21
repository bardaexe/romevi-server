// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pluto, built from the vendored sources and linked for mlua (its `external` way: this crate
//! compiles and links the interpreter, mlua's bindings call it), and the two calls mlua has no
//! name for. The only `unsafe` of the script runtime is here, so `romevi-script` forbids it.
use std::os::raw::c_int;

/// The Pluto release the vendored sources are (`pluto/UPSTREAM.md`).
pub const PLUTO_VERSION: &str = "0.14.0";

unsafe extern "C-unwind" {
    fn romevi_pluto_set_compatible(state: *mut mlua::lua_State, compatible: c_int);
    fn romevi_pluto_cpp_blocks() -> i64;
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

/// How many blocks Pluto's C++ code holds right now, outside the state's memory limit.
pub fn cpp_heap_blocks() -> i64 {
    // SAFETY: reads an atomic counter; no argument, no state.
    unsafe { romevi_pluto_cpp_blocks() }
}

#[cfg(test)]
mod tests;
