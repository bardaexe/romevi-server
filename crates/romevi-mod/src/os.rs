// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The few Windows calls the first DLL makes.

use std::ffi::{CStr, c_void};
use std::path::Path;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn DisableThreadLibraryCalls(module: *mut c_void) -> i32;
}

/// LOAD_WITH_ALTERED_SEARCH_PATH: the DLL's own folder is searched for what it needs, not the
/// program's.
const FROM_ITS_FOLDER: u32 = 0x8;
/// Where a program's header says its PE header is, and that one's field for the mapped size.
const PE_HEADER_AT: usize = 0x3C;
const SIZE_OF_IMAGE: usize = 0x50;

/// This DLL hears of no thread's start or end.
///
/// # Safety
/// `module` is this DLL's handle, as `DllMain` got it.
pub unsafe fn no_thread_calls(module: *mut c_void) {
    // SAFETY: the caller's promise.
    unsafe { DisableThreadLibraryCalls(module) };
}

/// The program this DLL was loaded into, as Windows mapped it.
pub fn program() -> &'static [u8] {
    // SAFETY: the program's own image: its headers are valid, every page of it stays mapped and
    // readable while the process runs. Bytes the program changes meanwhile are only compared.
    unsafe {
        let base = GetModuleHandleW(std::ptr::null()).cast::<u8>().cast_const();
        let header = base.add(PE_HEADER_AT).cast::<u32>().read_unaligned() as usize;
        let size = base
            .add(header + SIZE_OF_IMAGE)
            .cast::<u32>()
            .read_unaligned();
        std::slice::from_raw_parts(base, size as usize)
    }
}

/// A loaded DLL.
pub struct Dll(*mut c_void);

impl Dll {
    /// Load the DLL at `path`; it stays loaded.
    pub fn load(path: &Path) -> std::io::Result<Self> {
        use std::os::windows::ffi::OsStrExt;
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a NUL-terminated path of a file whose content was checked.
        let module =
            unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), FROM_ITS_FOLDER) };
        if module.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self(module))
    }

    pub fn export(&self, name: &CStr) -> Option<*mut c_void> {
        // SAFETY: a loaded DLL and a NUL-terminated name.
        let at = unsafe { GetProcAddress(self.0, name.as_ptr().cast()) };
        (!at.is_null()).then_some(at)
    }
}
