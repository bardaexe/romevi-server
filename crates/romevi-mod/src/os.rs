// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The few Windows calls the first DLL makes.

use std::ffi::{CStr, OsStr, OsString, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

/// STARTUPINFOW, with nothing asked for but its size.
#[repr(C)]
struct StartupInfo {
    size: u32,
    rest: [usize; 12],
}

/// PROCESS_INFORMATION.
#[repr(C)]
struct Started {
    process: *mut c_void,
    thread: *mut c_void,
    ids: [u32; 2],
}

const _: () = assert!(size_of::<StartupInfo>() == 104 && size_of::<Started>() == 24);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn CreateProcessW(
        program: *const u16,
        line: *mut u16,
        process: *const c_void,
        thread: *const c_void,
        inherit: i32,
        flags: u32,
        environment: *const c_void,
        folder: *const u16,
        startup: *const StartupInfo,
        started: *mut Started,
    ) -> i32;
    fn CloseHandle(handle: *mut c_void) -> i32;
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

/// Start `program` in its folder with `arguments` (plain words, no quotes in them), without a window
/// and with none of this process's open files and pipes: whoever reads the game's output would take a
/// program that holds it for the game.
pub fn start(program: &Path, arguments: &str) -> std::io::Result<()> {
    /// CREATE_NO_WINDOW.
    const ALWAYS: u32 = 0x0800_0000;
    let wide = |text: &OsStr| text.encode_wide().chain([0]).collect::<Vec<u16>>();
    let name = wide(program.as_os_str());
    let folder = wide(program.parent().unwrap_or(program).as_os_str());
    let mut line = OsString::from("\"");
    line.push(program);
    line.push(format!("\" {arguments}"));
    let mut line = wide(&line);
    let startup = StartupInfo {
        size: size_of::<StartupInfo>() as u32,
        rest: [0; 12],
    };
    let mut started = Started {
        process: std::ptr::null_mut(),
        thread: std::ptr::null_mut(),
        ids: [0; 2],
    };
    let none = std::ptr::null();
    // SAFETY: NUL-terminated texts, and structures of the sizes Windows expects,
    // all alive through the call; the two handles are ours and closed.
    unsafe {
        let made = CreateProcessW(
            name.as_ptr(),
            line.as_mut_ptr(),
            none,
            none,
            0,
            ALWAYS,
            none,
            folder.as_ptr(),
            &startup,
            &mut started,
        );
        if made == 0 {
            return Err(std::io::Error::last_os_error());
        }
        CloseHandle(started.process);
        CloseHandle(started.thread);
    }
    Ok(())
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
