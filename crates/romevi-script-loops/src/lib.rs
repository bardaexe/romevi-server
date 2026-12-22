// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Library functions of a script state whose work the instruction hook cannot count, because it
//! happens inside one call: they are counted before they run, and long ones charged to the
//! instruction limit.
//!
//! Each keeps Lua's own function, called in the same frame, so its results and its errors stay
//! what they are. A table with a `__len` of its own is worked on by a function in the scripts'
//! language instead ([`count_loops`]'s `own`), whose every step the hook counts. `string.find` for
//! plain text searches in time linear in the two lengths.
//!
//! A crate of its own because it speaks Lua's C API: `romevi-script` itself has no `unsafe`.
mod arguments;
mod counts;
mod find;

use counts::*;
use find::find;
use mlua::ffi::{self, lua_State};
use std::ffi::{CStr, c_int};

/// Places of a list one instruction pays for. A place costs a few nanoseconds, and a script that
/// works on ordinary lists must not notice.
const PLACES_PER_INSTRUCTION: u64 = 32;
/// Fewer places than this are not charged.
const FREE_PLACES: u64 = 64;
/// A counted function: its library, its name, and its count.
struct Counted {
    library: &'static CStr,
    name: &'static CStr,
    count: Count,
}

const COUNTED: &[Counted] = &[
    counted(c"table", c"insert", count_insert),
    counted(c"table", c"remove", count_remove),
    counted(c"table", c"move", count_move),
    counted(c"table", c"concat", count_concat),
    counted(c"table", c"unpack", count_unpack),
    counted(c"table", c"sort", count_sort),
    counted(c"string", c"rep", count_rep),
];

const fn counted(library: &'static CStr, name: &'static CStr, count: Count) -> Counted {
    Counted {
        library,
        name,
        count,
    }
}

/// Count the loops of `lua`'s library functions from now on. `charge` is called with the
/// instructions a long one is worth, and raises when the limit is reached; `own` holds, by name,
/// the functions that work on a table with a `__len` of its own.
pub fn count_loops(lua: &mlua::Lua, charge: mlua::Function, own: mlua::Table) -> mlua::Result<()> {
    // SAFETY: the closure runs protected, on a stack that holds exactly the two arguments; it
    // sets fields of the global library tables and leaves nothing it must free.
    unsafe { lua.exec_raw::<()>((charge, own), |state| install(state)) }
}

/// # Safety
/// The stack holds the charge function, then the table of the functions for a `__len`.
unsafe fn install(state: *mut lua_State) {
    unsafe {
        ffi::luaL_checkstack(state, 8, std::ptr::null());
        let charge = ffi::lua_absindex(state, -2);
        let own = ffi::lua_absindex(state, -1);
        for (place, entry) in COUNTED.iter().enumerate() {
            ffi::lua_getglobal(state, entry.library.as_ptr());
            ffi::lua_getfield(state, -1, entry.name.as_ptr());
            ffi::lua_pushvalue(state, charge);
            ffi::lua_getfield(state, own, entry.name.as_ptr());
            ffi::lua_pushinteger(state, place as ffi::lua_Integer);
            ffi::lua_pushcclosure(state, run_counted, 4);
            ffi::lua_setfield(state, -2, entry.name.as_ptr());
            ffi::lua_pop(state, 1);
        }
        ffi::lua_getglobal(state, c"string".as_ptr());
        ffi::lua_getfield(state, -1, c"find".as_ptr());
        ffi::lua_pushvalue(state, charge);
        ffi::lua_pushcclosure(state, find, 2);
        ffi::lua_setfield(state, -2, c"find".as_ptr());
        ffi::lua_pop(state, 1);
    }
}

/// Upvalues: Lua's function, what charges the limit, the function for a table with a `__len` of
/// its own (or nil), and the place in [`COUNTED`].
///
/// # Safety
/// Called by Lua only, as the closure [`install`] made.
unsafe extern "C-unwind" fn run_counted(state: *mut lua_State) -> c_int {
    unsafe {
        let own = ffi::lua_upvalueindex(3);
        if ffi::lua_type(state, own) != ffi::LUA_TNIL
            && ffi::lua_type(state, 1) == ffi::LUA_TTABLE
            && ffi::luaL_getmetafield(state, 1, c"__len".as_ptr()) != ffi::LUA_TNIL
        {
            ffi::lua_pop(state, 1);
            ffi::lua_pushvalue(state, own);
            ffi::lua_insert(state, 1);
            ffi::lua_call(state, ffi::lua_gettop(state) - 1, ffi::LUA_MULTRET);
            return ffi::lua_gettop(state);
        }
        let place = ffi::lua_tointegerx(state, ffi::lua_upvalueindex(4), std::ptr::null_mut());
        if let Some(entry) = COUNTED.get(place as usize) {
            charge(state, (entry.count)(state));
        }
        original(state)
    }
}

/// Call the function the closure keeps, in this frame.
///
/// # Safety
/// The running closure's first upvalue is a C function.
unsafe fn original(state: *mut lua_State) -> c_int {
    unsafe {
        match ffi::lua_tocfunction(state, ffi::lua_upvalueindex(1)) {
            Some(function) => function(state),
            None => 0,
        }
    }
}

/// Charge `places` to the limit when they are many: raises when it is reached.
///
/// # Safety
/// The running closure's second upvalue is the function that charges.
unsafe fn charge(state: *mut lua_State, places: u64) {
    if places < FREE_PLACES {
        return;
    }
    unsafe {
        ffi::luaL_checkstack(state, 2, std::ptr::null());
        ffi::lua_pushvalue(state, ffi::lua_upvalueindex(2));
        ffi::lua_pushinteger(state, (places / PLACES_PER_INSTRUCTION) as ffi::lua_Integer);
        ffi::lua_call(state, 1, 0);
    }
}
