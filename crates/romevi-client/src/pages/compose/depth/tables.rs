// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The method tables of Direct3D 12's own objects. A command list that is open has a table of its
//! own inside the object; only a closed one points at the table in Direct3D's module. One release
//! of Direct3D copies the module's table each time a list is opened, another only the first time.
//! So a method is followed in every table of that module that names it, for the lists to come, and
//! in the own table of each list there is already, when it is submitted ([`Own`]).

use std::ffi::c_void;

use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleHandleExW,
};
use windows::Win32::System::Memory::{
    MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_PROTECTION_FLAGS, PAGE_READONLY, PAGE_READWRITE,
    PAGE_WRITECOPY, VirtualQuery,
};
use windows::core::PCWSTR;

/// What a table's memory may be protected as.
const TABLES: [PAGE_PROTECTION_FLAGS; 3] = [PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY];

/// How far into a command list its own table may be, in bytes.
const OWN_MOST: usize = 0x4000;

/// Where a command list has the table it uses while it is open.
#[derive(Clone, Copy, Debug)]
pub(super) struct Own(usize);

impl Own {
    /// Learned from an open list; none when it uses a table outside itself.
    ///
    /// # Safety
    /// `list` is a live, open list.
    pub(super) unsafe fn of(list: *mut c_void) -> Option<Self> {
        // SAFETY: a COM object starts with the address of its table.
        let table = unsafe { *(list as *const usize) };
        table
            .checked_sub(list as usize)
            .filter(|inside| (1..OWN_MOST).contains(inside))
            .map(Self)
    }

    /// Put `ours` in place of `method` at `offset` bytes of `list`'s own table.
    ///
    /// # Safety
    /// `list` is a live, closed command list nobody opens during the call; `offset` is `method`'s
    /// place in such a table.
    pub(super) unsafe fn follow(
        self,
        list: *mut c_void,
        offset: usize,
        method: usize,
        ours: usize,
    ) {
        // SAFETY: a COM object starts with the address of its table, which has the method.
        let closed = unsafe { *((*(list as *const usize) + offset) as *const usize) };
        // Ours in the table it uses while closed: it is one of Direct3D's, with a table of its own.
        if closed != ours {
            return;
        }
        let slot = (list as usize + self.0 + offset) as *mut usize;
        // SAFETY: inside that object, by the caller's contract used by nobody now.
        unsafe {
            if *slot == method {
                *slot = ours;
            }
        }
    }
}

/// The method at `offset` bytes of `object`'s table, and every place in the tables of that table's
/// module that names it.
///
/// # Safety
/// `object` is a live COM object whose table has a method at `offset`, and is in a module.
pub(super) unsafe fn named(
    object: *mut c_void,
    offset: usize,
) -> Result<(usize, Vec<usize>), String> {
    // SAFETY: a COM object starts with the address of its table.
    let slot = unsafe { *(object as *const usize) } + offset;
    // SAFETY: the table's slot.
    let method = unsafe { *(slot as *const usize) };
    let mut module = Default::default();
    // SAFETY: an out value; the address is only looked up.
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(slot as *const u16),
            &mut module,
        )
    }
    .map_err(|_| "its method table is in no module".to_owned())?;
    let mut places = Vec::new();
    let mut at = module.0 as usize;
    let mut info = MEMORY_BASIC_INFORMATION::default();
    let size = size_of::<MEMORY_BASIC_INFORMATION>();
    // SAFETY: asks about an address; `info` is as large as said.
    while unsafe { VirtualQuery(Some(at as *const c_void), &mut info, size) } != 0
        && info.AllocationBase == module.0
    {
        if info.State == MEM_COMMIT && TABLES.contains(&info.Protect) {
            let start = info.BaseAddress as *const usize;
            // SAFETY: committed, readable memory of a loaded module.
            let words =
                unsafe { std::slice::from_raw_parts(start, info.RegionSize / size_of::<usize>()) };
            let found = words
                .iter()
                .enumerate()
                .filter(|(_, word)| **word == method);
            places.extend(found.map(|(index, _)| start as usize + index * size_of::<usize>()));
        }
        at = info.BaseAddress as usize + info.RegionSize;
    }
    Ok((method, places))
}
