// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pluto, built from the vendored sources and linked for mlua (its `external` way: this crate
//! compiles and links the interpreter, mlua's bindings call it), and the calls mlua has no
//! name for. The only `unsafe` of the script runtime is here, so `romevi-script` forbids it.
use std::ffi::CString;
use std::os::raw::{c_char, c_int};

pub mod record;

/// The Pluto release the vendored sources are (`pluto/UPSTREAM.md`).
pub const PLUTO_VERSION: &str = "0.14.0";

unsafe extern "C-unwind" {
    fn romevi_pluto_set_compatible(state: *mut mlua::lua_State, compatible: c_int);
    fn romevi_pluto_cpp_blocks() -> i64;
    fn romevi_pluto_set_contains(search: Contains);
    fn romevi_pluto_count_loops(state: *mut mlua::lua_State);
    fn romevi_pluto_load_compiled(
        state: *mut mlua::lua_State,
        bytes: *const u8,
        size: usize,
        name: *const c_char,
    );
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

/// A file of ROME VI's own, compiled once and loaded into many states without compiling it again.
///
/// It can only be made from source text, in this process: there is no way to make one from bytes,
/// so bytecode from a resource or a server never gets here. Pluto's loader refuses all bytecode.
pub struct Compiled {
    chunk: Vec<u8>,
    name: CString,
}

impl Compiled {
    /// Compiles `source` under the chunk name `name`, in Pluto's default mode and with the names
    /// and lines errors show. Its warnings go nowhere.
    pub fn new(source: &str, name: &str) -> mlua::Result<Self> {
        let lua = mlua::Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::new())?;
        lua.set_warning_function(|_, _, _| Ok(()));
        let function = lua
            .load(source)
            .set_name(name)
            .set_mode(mlua::ChunkMode::Text)
            .into_function()?;
        Ok(Self {
            chunk: function.dump(false),
            name: CString::new(name).map_err(mlua::Error::external)?,
        })
    }

    /// The file's function in `lua`, as if it had been compiled there.
    pub fn function(&self, lua: &mlua::Lua) -> mlua::Result<mlua::Function> {
        let (bytes, size) = (self.chunk.as_ptr(), self.chunk.len());
        let name = self.name.as_ptr();
        // SAFETY: the callback runs protected, and holds nothing to drop if Pluto raises. The bytes
        // and the name live in `self` for the call, and the chunk is one Pluto's own `lua_dump`
        // made in this process (`new` is the only constructor), so it is whole and of this build.
        unsafe {
            lua.exec_raw((), |state| {
                romevi_pluto_load_compiled(state, bytes, size, name)
            })
        }
    }
}

/// How many blocks Pluto's C++ code holds right now, outside the state's memory limit.
pub fn cpp_heap_blocks() -> i64 {
    // SAFETY: reads an atomic counter; no argument, no state.
    unsafe { romevi_pluto_cpp_blocks() }
}

#[cfg(test)]
mod tests;
