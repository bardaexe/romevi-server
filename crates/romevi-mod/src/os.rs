// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The few Windows calls the first DLL makes.

#[cfg(not(feature = "updater"))]
use std::ffi::OsString;
use std::ffi::{CStr, c_void};
use std::os::windows::ffi::OsStrExt;
#[cfg(not(feature = "updater"))]
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
#[cfg(not(feature = "updater"))]
use std::path::PathBuf;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    #[cfg(not(feature = "updater"))]
    fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, size: u32) -> u32;
    fn DisableThreadLibraryCalls(module: *mut c_void) -> i32;
    fn GetModuleHandleExW(flags: u32, name: *const c_void, module: *mut *mut c_void) -> i32;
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

/// This DLL's handle; `flags`: how else it is taken.
fn own_module(flags: u32) -> *mut c_void {
    /// GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS.
    const BY_ADDRESS: u32 = 4;
    let here = own_module as *const () as *const c_void;
    let mut module = std::ptr::null_mut();
    // SAFETY: an address in this DLL.
    unsafe { GetModuleHandleExW(BY_ADDRESS | flags, here, &mut module) };
    module
}

/// This DLL stays loaded until the game ends, whatever its loader does: its thread may run for minutes.
pub fn stay_loaded() {
    /// GET_MODULE_HANDLE_EX_FLAG_PIN.
    const PINNED: u32 = 1;
    own_module(PINNED);
}

/// GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT.
const ONLY_LOOKED_AT: u32 = 2;

/// Whether a `romevi.dll` from another place is in this process and came first: only one hosts ROME VI.
pub fn another_came_first() -> bool {
    let name: Vec<u16> = "romevi.dll".encode_utf16().chain([0]).collect();
    // SAFETY: a NUL-terminated name.
    let first = unsafe { GetModuleHandleW(name.as_ptr()) };
    !first.is_null() && first != own_module(ONLY_LOOKED_AT)
}

/// The folder this DLL was loaded from.
#[cfg(not(feature = "updater"))]
pub fn own_folder() -> Option<PathBuf> {
    /// The longest path Windows knows.
    const LONGEST: usize = 32 * 1024;
    let mut name = vec![0u16; LONGEST];
    // SAFETY: this DLL's handle, and a buffer of the size said.
    let length = unsafe {
        GetModuleFileNameW(
            own_module(ONLY_LOOKED_AT),
            name.as_mut_ptr(),
            LONGEST as u32,
        )
    } as usize;
    let path = PathBuf::from(OsString::from_wide(name.get(..length)?));
    path.parent().map(Path::to_path_buf)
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
