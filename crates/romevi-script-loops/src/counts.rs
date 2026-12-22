// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What each counted function is worth before it runs, in places it goes through.
//!
//! Every function here reads the arguments of the call that is running and changes nothing. Their
//! common safety rule: `state` is the state of a running call of a counted function.
use crate::arguments::{integer_or, length};
use mlua::ffi::{self, lua_State};

/// What the function a script called is worth, in places.
pub(crate) type Count = unsafe fn(*mut lua_State) -> u64;

/// No state has the memory or the stack for more results at once: Lua's own function says so.
const MOST_RESULTS: u64 = 1 << 24;
/// Bytes written or searched for the cost of one place, and the most a state can hold.
pub(crate) const BYTES_PER_PLACE: u64 = 16;
const MOST_BYTES: u64 = 1 << 24;

/// The places from `first` to `last`, both counted.
fn places(first: i64, last: i64) -> u64 {
    if last < first {
        return 0;
    }
    last.abs_diff(first).saturating_add(1)
}

pub(crate) unsafe fn count_insert(state: *mut lua_State) -> u64 {
    unsafe {
        // `table.insert(t, value)` moves nothing.
        if ffi::lua_gettop(state) != 3 {
            return 0;
        }
        match integer_or(state, 2, 0) {
            at if at < 1 => 0,
            at => places(at, length(state, 1)),
        }
    }
}

pub(crate) unsafe fn count_remove(state: *mut lua_State) -> u64 {
    unsafe {
        let length = length(state, 1);
        match integer_or(state, 2, length) {
            at if at < 1 => 0,
            at => places(at, length),
        }
    }
}

pub(crate) unsafe fn count_move(state: *mut lua_State) -> u64 {
    unsafe { places(integer_or(state, 2, 1), integer_or(state, 3, 0)) }
}

pub(crate) unsafe fn count_concat(state: *mut lua_State) -> u64 {
    unsafe {
        places(
            integer_or(state, 3, 1),
            integer_or(state, 4, length(state, 1)),
        )
    }
}

pub(crate) unsafe fn count_unpack(state: *mut lua_State) -> u64 {
    let all = unsafe {
        places(
            integer_or(state, 2, 1),
            integer_or(state, 3, length(state, 1)),
        )
    };
    // More than a stack holds fails at once.
    if all > MOST_RESULTS { 0 } else { all }
}

pub(crate) unsafe fn count_sort(state: *mut lua_State) -> u64 {
    /// Comparisons without a function of the script's are cheap: four for a place.
    const COMPARISONS_PER_PLACE: u64 = 4;
    let length = unsafe { ffi::lua_rawlen(state, 1) } as u64;
    let rounds = u64::from(u64::BITS - length.leading_zeros());
    length / COMPARISONS_PER_PLACE * rounds
}

pub(crate) unsafe fn count_rep(state: *mut lua_State) -> u64 {
    unsafe {
        let each = (length(state, 1) + length(state, 3)) as u64;
        let times = u64::try_from(integer_or(state, 2, 0)).unwrap_or(0);
        match each.checked_mul(times) {
            // More than a state holds fails at once.
            Some(bytes) if bytes <= MOST_BYTES => bytes / BYTES_PER_PLACE,
            _ => 0,
        }
    }
}
