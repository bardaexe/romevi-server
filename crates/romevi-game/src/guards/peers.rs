// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/code_patch.rs` (the threads of the process, opened from a snapshot). Changed by the
// ROME VI contributors, 2026: a file of its own, and the threads are asked of the process itself first.

//! The other threads of this process, opened so that a patch can stop them ([`super::patch`]).
//!
//! Windows walks a process's own threads quickly ([`own`]). A snapshot ([`from_a_snapshot`]) lists the
//! threads of the whole PC each time, a good part of a second in a running game, and a join from single
//! player places over a hundred patches: it is taken only where the first way does not exist.

use std::ffi::c_void;

use super::kernel::GetCurrentProcess;
use super::patch::{NOT_OPENED, Refused};

pub(super) type Handle = *mut c_void;

const INVALID_HANDLE: Handle = -1isize as Handle;
const SNAPSHOT_THREADS: u32 = 0x4;
const THREAD_GET_CONTEXT: u32 = 0x0008;
const THREAD_SUSPEND_RESUME: u32 = 0x0002;
/// The right to ask a handle which thread it is.
const THREAD_QUERY_LIMITED_INFORMATION: u32 = 0x0800;
/// The right to wait for a thread to end.
const THREAD_SYNCHRONIZE: u32 = 0x0010_0000;
const ACCESS: u32 = THREAD_GET_CONTEXT
    | THREAD_SUSPEND_RESUME
    | THREAD_QUERY_LIMITED_INFORMATION
    | THREAD_SYNCHRONIZE;
/// What `OpenThread` fails with for a thread that exited after the snapshot.
const ERROR_INVALID_PARAMETER: u32 = 87;
/// `STATUS_SUCCESS`, and `STATUS_NO_MORE_ENTRIES`: every thread was given.
const SUCCESS: i32 = 0;
const NO_MORE_ENTRIES: i32 = 0x8000_001A_u32 as i32;

/// `THREADENTRY32`.
#[repr(C)]
struct ThreadEntry {
    size: u32,
    usage: u32,
    thread: u32,
    process: u32,
    base_priority: i32,
    delta_priority: i32,
    flags: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, process: u32) -> Handle;
    fn Thread32First(snapshot: Handle, entry: *mut ThreadEntry) -> i32;
    fn Thread32Next(snapshot: Handle, entry: *mut ThreadEntry) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
    fn GetLastError() -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetThreadId(thread: Handle) -> u32;
    fn OpenThread(access: u32, inherit: i32, thread: u32) -> Handle;
    fn ResumeThread(thread: Handle) -> u32;
    fn GetModuleHandleA(name: *const u8) -> Handle;
    fn GetProcAddress(module: Handle, name: *const u8) -> usize;
}

/// `NtGetNextThread(process, after, access, attributes, flags, out)`.
type NextThread = unsafe extern "system" fn(Handle, Handle, u32, u32, u32, *mut Handle) -> i32;

pub(super) struct Thread {
    pub(super) handle: Handle,
    /// Stopped by us.
    pub(super) held: bool,
}

pub(super) struct Threads(pub(super) Vec<Thread>);

impl Threads {
    fn push(&mut self, handle: Handle) {
        self.0.push(Thread {
            handle,
            held: false,
        });
    }
}

impl Drop for Threads {
    fn drop(&mut self) {
        for thread in self.0.iter().rev() {
            // SAFETY: handles this opened, resumed if this stopped them.
            unsafe {
                if thread.held {
                    ResumeThread(thread.handle);
                }
                CloseHandle(thread.handle);
            }
        }
    }
}

/// Every other thread of this process, opened.
pub(super) fn peers() -> Result<Threads, Refused> {
    match own() {
        Some(threads) => Ok(threads),
        None => from_a_snapshot(),
    }
}

/// The function that walks a process's threads; none where Windows (or what stands in for it) lacks it.
fn next_thread() -> Option<NextThread> {
    // SAFETY: names that end in a zero byte; the module is in every process.
    unsafe {
        let module = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
        let found = GetProcAddress(module, c"NtGetNextThread".as_ptr().cast());
        (found != 0).then(|| std::mem::transmute::<usize, NextThread>(found))
    }
}

/// Every other thread of this process, asked of the process itself; none when it does not say.
fn own() -> Option<Threads> {
    let next = next_thread()?;
    // SAFETY: a plain query of this thread.
    let current = unsafe { GetCurrentThreadId() };
    let mut threads = Threads(Vec::new());
    // The walk goes on from the last handle, so our own thread's is closed only once it moved on.
    let mut ourselves = Threads(Vec::new());
    let mut after: Handle = std::ptr::null_mut();
    loop {
        let mut found: Handle = std::ptr::null_mut();
        // SAFETY: this process's pseudo-handle, the last handle it gave (still open) and a place of ours.
        match unsafe { next(GetCurrentProcess(), after, ACCESS, 0, 0, &mut found) } {
            SUCCESS => {}
            NO_MORE_ENTRIES => return Some(threads),
            _ => return None,
        }
        // SAFETY: the handle it just gave, with the right to ask it.
        if unsafe { GetThreadId(found) } == current {
            ourselves.push(found);
        } else {
            threads.push(found);
        }
        after = found;
    }
}

/// Every other thread of this process, from a snapshot of the PC's.
fn from_a_snapshot() -> Result<Threads, Refused> {
    let mut threads = Threads(Vec::new());
    // SAFETY: a snapshot of the threads, closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(SNAPSHOT_THREADS, 0) };
    if snapshot == INVALID_HANDLE {
        return Err("thread snapshot failed");
    }
    // SAFETY: an all-integer struct, zeroed; its size set as the call asks.
    let mut entry: ThreadEntry = unsafe { std::mem::zeroed() };
    entry.size = size_of::<ThreadEntry>() as u32;
    // SAFETY: the snapshot and an entry of ours.
    let mut more = unsafe { Thread32First(snapshot, &mut entry) };
    if more == 0 {
        // SAFETY: the snapshot opened above.
        unsafe { CloseHandle(snapshot) };
        return Err("thread enumeration failed");
    }
    // SAFETY: plain queries of this process and thread.
    let (process, current) = unsafe { (GetCurrentProcessId(), GetCurrentThreadId()) };
    while more != 0 {
        if entry.process == process && entry.thread != current {
            // SAFETY: opens a thread by id; checked below.
            let handle = unsafe { OpenThread(ACCESS, 0, entry.thread) };
            if !handle.is_null() {
                threads.push(handle);
            // Snapshot entries can exit before OpenThread. An absent thread cannot execute the patched
            // bytes; other failures (including denied access to a live peer) refuse this try.
            // SAFETY: the last error of this thread.
            } else if unsafe { GetLastError() } != ERROR_INVALID_PARAMETER {
                // SAFETY: the snapshot opened above.
                unsafe { CloseHandle(snapshot) };
                return Err(NOT_OPENED);
            }
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(snapshot, &mut entry) };
    }
    // SAFETY: the snapshot opened above.
    unsafe { CloseHandle(snapshot) };
    Ok(threads)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn ids(threads: &Threads) -> Vec<u32> {
        let id = |thread: &Thread| {
            // SAFETY: an open handle with the right to ask it.
            unsafe { GetThreadId(thread.handle) }
        };
        threads.0.iter().map(id).collect()
    }

    #[test]
    fn both_ways_give_the_other_threads_and_never_our_own() {
        let (tell, told) = mpsc::channel();
        let (end, ended) = mpsc::channel::<()>();
        let other = std::thread::spawn(move || {
            // SAFETY: a plain query.
            tell.send(unsafe { GetCurrentThreadId() }).unwrap();
            let _ = ended.recv();
        });
        let other_id = told.recv().unwrap();
        // SAFETY: a plain query.
        let own_id = unsafe { GetCurrentThreadId() };
        for threads in [own().expect("Windows has it"), from_a_snapshot().unwrap()] {
            let ids = ids(&threads);
            assert!(ids.contains(&other_id));
            assert!(!ids.contains(&own_id));
        }
        drop(end);
        other.join().unwrap();
    }
}
