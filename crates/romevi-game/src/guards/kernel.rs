// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026. The system's memory functions the guards, the clock's hooks and their tests use, declared once
// with the types the rest of romevi-game gives them (`callhook.rs`, `image/memory.rs`).

//! Memory of our own for stubs and pages, and making written code run.

use std::ffi::c_void;

/// `MEM_COMMIT | MEM_RESERVE`.
pub(crate) const COMMIT_RESERVE: u32 = 0x3000;
/// `MEM_RELEASE`.
pub(crate) const RELEASE: u32 = 0x8000;
/// `PAGE_READWRITE`.
pub(crate) const READWRITE: u32 = 0x04;
/// `PAGE_EXECUTE_READ`.
pub(crate) const EXECUTE_READ: u32 = 0x20;
/// `PAGE_EXECUTE_READWRITE`: for the tests' own code.
#[cfg(test)]
pub(crate) const EXECUTE_READWRITE: u32 = 0x40;

#[link(name = "kernel32")]
unsafe extern "system" {
    pub(crate) fn VirtualAlloc(
        at: *mut c_void,
        size: usize,
        kind: u32,
        protect: u32,
    ) -> *mut c_void;
    pub(crate) fn VirtualFree(at: *mut c_void, size: usize, kind: u32) -> i32;
    pub(crate) fn VirtualProtect(
        at: *const c_void,
        size: usize,
        protect: u32,
        old: *mut u32,
    ) -> i32;
    pub(crate) fn FlushInstructionCache(
        process: *mut c_void,
        at: *const c_void,
        size: usize,
    ) -> i32;
    pub(crate) fn GetCurrentProcess() -> *mut c_void;
}

/// New memory of our own, `size` bytes with `protect`; null when there is none.
pub(crate) fn allocate(size: usize, protect: u32) -> *mut u8 {
    // SAFETY: asks for new memory; touches nothing of anyone else's.
    unsafe { VirtualAlloc(std::ptr::null_mut(), size, COMMIT_RESERVE, protect).cast() }
}

/// New memory of our own at `at` (the system rounds it down to its step), `size` bytes with
/// `protect`; null when that place is taken or there is none.
pub(crate) fn allocate_at(at: usize, size: usize, protect: u32) -> *mut u8 {
    // SAFETY: asks for new memory at a free place; the system refuses a place that is taken.
    unsafe { VirtualAlloc(at as *mut c_void, size, COMMIT_RESERVE, protect).cast() }
}

/// Where new memory may start: the system's allocation granularity (64 KiB on x86-64 Windows).
pub(crate) const GRANULARITY: usize = 0x1_0000;

/// New memory of our own like [`allocate`], at most `reach` bytes below `near` (for code a
/// `call rel32` near `near` reaches): each granule below it is tried in turn. Null when none is
/// free.
pub(crate) fn allocate_below(near: usize, reach: usize, size: usize, protect: u32) -> *mut u8 {
    let lowest = near.saturating_sub(reach).max(GRANULARITY);
    let mut at = (near & !(GRANULARITY - 1)).saturating_sub(GRANULARITY);
    while at >= lowest {
        let got = allocate_at(at, size, protect);
        if !got.is_null() {
            return got;
        }
        at -= GRANULARITY;
    }
    std::ptr::null_mut()
}

/// Gives back memory [`allocate`] gave.
///
/// # Safety
/// `at` came from [`allocate`], and nothing runs or reads in it any more.
pub(crate) unsafe fn free(at: *mut u8) {
    // SAFETY: the caller's promise.
    unsafe { VirtualFree(at.cast(), 0, RELEASE) };
}

/// Sets how `size` bytes at `at` may be used; false when the system refuses.
///
/// # Safety
/// The bytes are ours to change, and no thread runs code there that this would break.
pub(crate) unsafe fn protect(at: *const u8, size: usize, protect: u32) -> bool {
    let mut old = 0;
    // SAFETY: the caller's promise.
    unsafe { VirtualProtect(at.cast(), size, protect, &mut old) != 0 }
}

/// Makes sure the processor runs the code just written at `at`.
pub(crate) fn flush(at: *const u8, size: usize) {
    // SAFETY: only drops what the processor kept of those bytes.
    unsafe { FlushInstructionCache(GetCurrentProcess(), at.cast(), size) };
}
