// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Windows calls only the updater makes.

use std::ffi::{OsStr, OsString, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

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
    fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
    fn GetExitCodeProcess(process: *mut c_void, code: *mut u32) -> i32;
    fn GetSystemDirectoryW(folder: *mut u16, size: u32) -> u32;
    fn GetDiskFreeSpaceExW(
        folder: *const u16,
        mine: *mut u64,
        whole: *mut u64,
        free: *mut u64,
    ) -> i32;
    fn GetCurrentThread() -> *mut c_void;
    fn SetThreadPriority(thread: *mut c_void, priority: i32) -> i32;
}

/// The calling thread gives way to the game's. Not Windows' background mode: its reads and writes come
/// last too, and beside a game that loads all the time they hardly came at all.
pub fn let_the_game_first() {
    /// THREAD_PRIORITY_BELOW_NORMAL.
    const BELOW_NORMAL: i32 = -1;
    // SAFETY: the calling thread's own handle.
    unsafe { SetThreadPriority(GetCurrentThread(), BELOW_NORMAL) };
}

/// Windows' folder of its own DLLs.
pub fn windows_folder() -> Option<PathBuf> {
    const LONGEST: usize = 512;
    let mut folder = [0u16; LONGEST];
    // SAFETY: a buffer of the size said.
    let length = unsafe { GetSystemDirectoryW(folder.as_mut_ptr(), LONGEST as u32) } as usize;
    let folder = folder.get(..length).filter(|folder| !folder.is_empty())?;
    Some(OsString::from_wide(folder).into())
}

/// What this Windows user may still write on the disk of `folder`, in bytes.
pub fn free_bytes(folder: &Path) -> Option<u64> {
    let folder: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let (mut mine, none) = (0, std::ptr::null_mut());
    // SAFETY: a NUL-terminated path and a number to write to.
    let told = unsafe { GetDiskFreeSpaceExW(folder.as_ptr(), &mut mine, none, none) };
    (told != 0).then_some(mine)
}

/// Run `program` in its folder with `arguments` (plain words, no quotes in them), without a window
/// and with none of this process's open files and pipes: whoever reads the game's output would take a
/// program that holds it for the game. Waits for its end; its exit code.
pub fn run(program: &Path, arguments: &str) -> std::io::Result<u32> {
    /// INFINITE.
    const AS_LONG_AS_IT_TAKES: u32 = u32::MAX;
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
        let mut code = u32::MAX;
        WaitForSingleObject(started.process, AS_LONG_AS_IT_TAKES);
        GetExitCodeProcess(started.process, &mut code);
        CloseHandle(started.process);
        CloseHandle(started.thread);
        Ok(code)
    }
}
