// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The arguments of the running call, read as Lua's own functions read them.
use mlua::ffi::{self, lua_State};
use std::ffi::c_int;

/// Argument `index` when it is a string.
///
/// # Safety
/// The bytes are the string's own: they stay while it is on the stack, which the caller keeps so.
pub(crate) unsafe fn string<'a>(state: *mut lua_State, index: c_int) -> Option<&'a [u8]> {
    unsafe {
        if ffi::lua_type(state, index) != ffi::LUA_TSTRING {
            return None;
        }
        let mut length = 0;
        let bytes = ffi::lua_tolstring(state, index, &mut length);
        (!bytes.is_null()).then(|| std::slice::from_raw_parts(bytes.cast::<u8>(), length))
    }
}

/// Argument `index` when it is a whole number, or text of one, as Lua's functions take it.
pub(crate) unsafe fn integer(state: *mut lua_State, index: c_int) -> Option<i64> {
    let mut whole = 0;
    let value = unsafe { ffi::lua_tointegerx(state, index, &mut whole) };
    (whole != 0).then_some(value)
}

/// Argument `index` as a whole number, or `otherwise` (Lua's function refuses what is not one).
pub(crate) unsafe fn integer_or(state: *mut lua_State, index: c_int, otherwise: i64) -> i64 {
    unsafe { integer(state, index) }.unwrap_or(otherwise)
}

/// The length of argument `index`, its `__len` not asked.
pub(crate) unsafe fn length(state: *mut lua_State, index: c_int) -> i64 {
    unsafe { ffi::lua_rawlen(state, index) as i64 }
}
