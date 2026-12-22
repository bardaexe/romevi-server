// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `string.find`, whose search for plain text takes time linear in the two lengths.
use crate::{
    arguments::{integer, string},
    charge,
    counts::BYTES_PER_PLACE,
    original,
};
use mlua::ffi::{self, lua_State};
use std::ffi::c_int;

/// The characters that make a `string.find` pattern more than plain text (lstrlib.c).
const SPECIALS: &[u8] = b"^$*+?.([%-";

/// `string.find`: plain text here, a pattern by Lua's own function. Upvalues: Lua's function and
/// what charges the limit.
///
/// # Safety
/// Called by Lua only, as the closure [`install`] made.
pub(crate) unsafe extern "C-unwind" fn find(state: *mut lua_State) -> c_int {
    unsafe {
        let (Some(text), Some(wanted)) = (string(state, 1), string(state, 2)) else {
            return original(state);
        };
        let plain = ffi::lua_toboolean(state, 4) != 0;
        if !plain && wanted.iter().any(|byte| SPECIALS.contains(byte)) {
            return original(state);
        }
        let from = match ffi::lua_type(state, 3) {
            ffi::LUA_TNONE | ffi::LUA_TNIL => 0,
            _ => match integer(state, 3) {
                Some(from) => start(from, text.len()),
                None => return original(state),
            },
        };
        let Some(rest) = text.get(from..) else {
            ffi::lua_pushnil(state);
            return 1;
        };
        let found = memchr::memmem::find(rest, wanted);
        let gone = found.unwrap_or(rest.len()) + wanted.len();
        charge(state, gone as u64 / BYTES_PER_PLACE);
        match found {
            Some(at) => {
                let first = from + at;
                ffi::lua_pushinteger(state, first as ffi::lua_Integer + 1);
                ffi::lua_pushinteger(state, (first + wanted.len()) as ffi::lua_Integer);
                2
            }
            None => {
                ffi::lua_pushnil(state);
                1
            }
        }
    }
}

/// Lua's `posrelatI` less one: where a search that starts at the place `from` begins.
fn start(from: i64, length: usize) -> usize {
    match usize::try_from(from) {
        Ok(from) => from.saturating_sub(1),
        Err(_) => {
            let back = usize::try_from(from.unsigned_abs()).unwrap_or(usize::MAX);
            length.saturating_sub(back)
        }
    }
}
