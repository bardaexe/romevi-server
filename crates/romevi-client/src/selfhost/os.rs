// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The Windows calls the self-hosted mode makes, declared here (plain Win32, stable since
//! Windows 7 or 10 and in Wine), and small helpers over them.

use std::ffi::c_void;
use std::path::PathBuf;

pub type Hwnd = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
pub struct Msg {
    pub hwnd: Hwnd,
    pub message: u32,
    pub wparam: usize,
    pub lparam: isize,
    pub time: u32,
    pub pt: Point,
    pub private: u32,
}

/// THREADENTRY32.
#[repr(C)]
#[derive(Default)]
struct ThreadEntry {
    size: u32,
    usage: u32,
    thread: u32,
    process: u32,
    priority: [i32; 2],
    flags: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    pub fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    pub fn GetModuleFileNameW(module: *mut c_void, out: *mut u16, size: u32) -> u32;
    pub fn K32EnumProcessModules(
        process: *mut c_void,
        modules: *mut *mut c_void,
        size: u32,
        needed: *mut u32,
    ) -> i32;
    pub fn GetCurrentProcess() -> *mut c_void;
    pub fn GetCurrentProcessId() -> u32;
    pub fn GetCurrentThread() -> *mut c_void;
    fn CreateToolhelp32Snapshot(flags: u32, process: u32) -> *mut c_void;
    fn Thread32First(snapshot: *mut c_void, entry: *mut ThreadEntry) -> i32;
    fn Thread32Next(snapshot: *mut c_void, entry: *mut ThreadEntry) -> i32;
    fn OpenThread(access: u32, inherit: i32, thread: u32) -> *mut c_void;
    fn CloseHandle(handle: *mut c_void) -> i32;
    pub fn ReadProcessMemory(
        process: *mut c_void,
        at: *const c_void,
        out: *mut c_void,
        size: usize,
        read: *mut usize,
    ) -> i32;
    fn GetCommandLineW() -> *const u16;
    pub fn GetWindowsDirectoryW(out: *mut u16, size: u32) -> u32;
    pub fn LocalFree(memory: *mut c_void) -> *mut c_void;
    pub fn CreateEventW(
        attributes: *const c_void,
        manual: i32,
        initial: i32,
        name: *const u16,
    ) -> *mut c_void;
    pub fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    pub fn GetAsyncKeyState(vk: i32) -> i16;
    pub fn GetCursorPos(point: *mut Point) -> i32;
    pub fn ScreenToClient(hwnd: Hwnd, point: *mut Point) -> i32;
    pub fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
    pub fn GetForegroundWindow() -> Hwnd;
    pub fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
    pub fn SetWindowLongPtrW(hwnd: Hwnd, index: i32, value: isize) -> isize;
    pub fn GetWindowLongPtrW(hwnd: Hwnd, index: i32) -> isize;
    pub fn CallWindowProcW(
        previous: isize,
        hwnd: Hwnd,
        message: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize;
    pub fn PeekMessageW(msg: *mut Msg, hwnd: Hwnd, first: u32, last: u32, remove: u32) -> i32;
    pub fn SetCursor(cursor: *mut c_void) -> *mut c_void;
    pub fn LoadCursorW(instance: *mut c_void, name: *const u16) -> *mut c_void;
    pub fn ClipCursor(rect: *const Rect) -> i32;
}

pub const GWLP_WNDPROC: i32 = -4;
/// Windows' own cursors by the number a page asks for: the arrow, the hand, the text beam, the
/// four ways, left and right, up and down, and forbidden.
pub const CURSORS: [usize; 7] = [32512, 32649, 32513, 32646, 32644, 32645, 32648];
pub const RID_INPUT: u32 = 0x1000_0003;

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// A module's full path.
pub fn module_path(module: *mut c_void) -> Option<String> {
    let mut buffer = vec![0u16; 1024];
    // SAFETY: a buffer of that many characters.
    let length = unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) };
    (length > 0 && (length as usize) < buffer.len())
        .then(|| String::from_utf16_lossy(&buffer[..length as usize]))
}

/// Where a program's header says its PE header is, and that one's field for the mapped size.
const PE_HEADER_AT: usize = 0x3C;
const SIZE_OF_IMAGE: usize = 0x50;

/// The program this DLL runs in, as Windows mapped it.
pub fn program() -> &'static [u8] {
    // SAFETY: the program's own image: its headers are valid, and every page of it stays mapped
    // and readable while the process runs. Bytes it changes meanwhile are only compared.
    unsafe {
        let base = program_base() as *const u8;
        let header = base.add(PE_HEADER_AT).cast::<u32>().read_unaligned() as usize;
        let size = base
            .add(header + SIZE_OF_IMAGE)
            .cast::<u32>()
            .read_unaligned();
        std::slice::from_raw_parts(base, size as usize)
    }
}

/// Where the program  is mapped.
pub fn program_base() -> usize {
    // SAFETY: the program's own handle.
    unsafe { GetModuleHandleW(std::ptr::null()) as usize }
}

/// The folder of the program .
pub fn program_dir() -> Option<PathBuf> {
    module_path(std::ptr::null_mut())
        .map(PathBuf::from)
        .and_then(|p| p.parent().map(PathBuf::from))
}

/// The folder of the module that holds `address` (this DLL, given one of its functions).
pub fn own_dir(address: usize) -> Option<PathBuf> {
    unsafe extern "system" {
        fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut *mut c_void) -> i32;
    }
    const FROM_ADDRESS: u32 = 0x4;
    const UNCHANGED_REFCOUNT: u32 = 0x2;
    let mut module = std::ptr::null_mut();
    // SAFETY: `address` is code of a loaded module; the handle is not counted.
    let found = unsafe {
        GetModuleHandleExW(
            FROM_ADDRESS | UNCHANGED_REFCOUNT,
            address as *const u16,
            &mut module,
        )
    };
    (found != 0)
        .then(|| module_path(module))
        .flatten()
        .map(PathBuf::from)
        .and_then(|p| p.parent().map(PathBuf::from))
}

/// Windows' folder (`C:\Windows`; Wine's `C:\windows`).
pub fn windows_dir() -> String {
    let mut buffer = [0u16; 260];
    // SAFETY: a buffer of that many characters.
    let length = unsafe { GetWindowsDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) };
    String::from_utf16_lossy(&buffer[..(length as usize).min(buffer.len())])
}

/// The whole command line, as Windows gave it to the process.
pub fn command_line() -> String {
    /// The longest Windows allows, in characters.
    const LONGEST: usize = 32_768;
    // SAFETY: Windows' own NUL-terminated string, there for the process's whole life.
    unsafe {
        let line = GetCommandLineW();
        let length = (0..LONGEST).take_while(|&at| *line.add(at) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(line, length))
    }
}

/// Every module loaded in the process, by full path.
pub fn loaded_modules() -> Vec<String> {
    let mut modules = vec![std::ptr::null_mut::<c_void>(); 1024];
    let mut needed = 0u32;
    // SAFETY: a buffer of that many handles.
    let ok = unsafe {
        K32EnumProcessModules(
            GetCurrentProcess(),
            modules.as_mut_ptr(),
            (modules.len() * size_of::<*mut c_void>()) as u32,
            &mut needed,
        )
    };
    if ok == 0 {
        return Vec::new();
    }
    let count = (needed as usize / size_of::<*mut c_void>()).min(modules.len());
    modules[..count]
        .iter()
        .filter_map(|&m| module_path(m))
        .collect()
}

/// An export of a loaded module.
pub fn export(module: &str, name: &core::ffi::CStr) -> Option<usize> {
    let module_name = wide(module);
    // SAFETY: NUL-terminated strings.
    let handle = unsafe { GetModuleHandleW(module_name.as_ptr()) };
    if handle.is_null() {
        return None;
    }
    // SAFETY: as above.
    let at = unsafe { GetProcAddress(handle, name.as_ptr().cast()) };
    (!at.is_null()).then_some(at as usize)
}

/// Under Wine or Proton (its `ntdll.dll` exports `wine_get_version`).
pub fn wine() -> bool {
    export("ntdll.dll", c"wine_get_version").is_some()
}

/// Copy `out.len()` bytes from `address`, false when any is not readable. Never faults.
pub fn read(address: usize, out: &mut [u8]) -> bool {
    let mut done = 0;
    // SAFETY: ReadProcessMemory refuses unmapped addresses; `out` is ours.
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            address as *const c_void,
            out.as_mut_ptr().cast(),
            out.len(),
            &mut done,
        )
    };
    ok != 0 && done == out.len()
}

/// Memory of this process as a PE source (checked reads).
pub struct Memory(pub usize);

impl super::pe::Source for Memory {
    fn read(&self, offset: u64, out: &mut [u8]) -> bool {
        usize::try_from(offset)
            .ok()
            .and_then(|o| self.0.checked_add(o))
            .is_some_and(|at| read(at, out))
    }
}

/// The calling thread's description (the runtime names the one it runs the title on), where Windows has
/// `GetThreadDescription` (Windows 10 1607 and later, recent Wine).
pub fn thread_description() -> Option<String> {
    // SAFETY: the calling thread's own handle.
    unsafe { description(GetCurrentThread()) }
}

/// Whether a thread of this process has this description now; none when Windows cannot say.
pub fn has_thread(name: &str) -> Option<bool> {
    /// TH32CS_SNAPTHREAD, THREAD_QUERY_LIMITED_INFORMATION, INVALID_HANDLE_VALUE.
    const THREADS: u32 = 4;
    const ASK: u32 = 0x800;
    const INVALID: isize = -1;
    export("kernel32.dll", c"GetThreadDescription")?;
    // SAFETY: a snapshot of our own, walked with an entry of the size it says, and closed.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(THREADS, 0);
        if snapshot as isize == INVALID {
            return None;
        }
        let mut entry = ThreadEntry {
            size: size_of::<ThreadEntry>() as u32,
            ..ThreadEntry::default()
        };
        let mut found = false;
        let mut more = Thread32First(snapshot, &mut entry) != 0;
        while more && !found {
            if entry.process == GetCurrentProcessId() {
                let thread = OpenThread(ASK, 0, entry.thread);
                if !thread.is_null() {
                    found = description(thread).is_some_and(|named| named == name);
                    CloseHandle(thread);
                }
            }
            more = Thread32Next(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
        Some(found)
    }
}

/// A thread's description.
///
/// # Safety
/// `thread` is a thread's handle that may be asked for it.
unsafe fn description(thread: *mut c_void) -> Option<String> {
    type Describe = unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> i32;
    let at = export("kernel32.dll", c"GetThreadDescription")?;
    // SAFETY: the export has this signature.
    let describe: Describe = unsafe { std::mem::transmute(at) };
    let mut text = std::ptr::null_mut();
    // SAFETY: the caller's thread; Windows allocates the text, freed below.
    if unsafe { describe(thread, &mut text) } < 0 || text.is_null() {
        return None;
    }
    let mut length = 0;
    // SAFETY: a NUL-terminated string Windows wrote.
    while unsafe { *text.add(length) } != 0 && length < 256 {
        length += 1;
    }
    // SAFETY: `length` characters read above.
    let description = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, length) });
    // SAFETY: allocated by Windows with LocalAlloc.
    unsafe { LocalFree(text.cast()) };
    Some(description)
}

/// Point the import `dll!name` of the loaded module at `base` to `replacement`; what it held.
/// The module's import directory must be intact (a module Windows loaded: the runtime's program).
pub fn patch_import(base: usize, dll: &str, name: &str, replacement: usize) -> Option<usize> {
    use super::pe::{Import, Pe, find};
    let memory = Memory(base);
    let pe = Pe::parse(&memory, false)?;
    let slots = pe.import_slots(&memory)?;
    let slot = find(&slots, dll, &Import::Name(name.into()))?;
    // SAFETY: an import slot of a loaded module (8-byte aligned in the IAT); only this thread
    // writes it.
    unsafe { romevi_game::callhook::write_slot(base + slot as usize, replacement) }.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_is_found_by_its_description_while_it_runs() {
        const NAME: &str = "romevi-a-test-thread";
        assert_eq!(has_thread(NAME), Some(false));
        let (ends, ending) = std::sync::mpsc::channel::<()>();
        let (runs, running) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name(NAME.into())
            .spawn(move || {
                runs.send(thread_description()).unwrap();
                let _ = ending.recv();
            })
            .unwrap();
        assert_eq!(running.recv().unwrap().as_deref(), Some(NAME));
        assert_eq!(has_thread(NAME), Some(true));
        drop(ends);
        thread.join().unwrap();
        assert_eq!(has_thread(NAME), Some(false));
    }
}
