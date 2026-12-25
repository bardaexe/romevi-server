// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The Windows job the player's launcher may have put the game into, and a parent outside it.
//!
//! What the game starts is in its job too. A launcher may let the job end everything in it once the
//! game closed: ROME VI's program, which closes the game to start it again on a server, would end
//! with it. Only such a job is left, by its own setting and whichever launcher made it: the program is
//! started as a child of the player's launcher, which is where the game came from. A job that ends
//! nothing is stayed in, as its launcher may follow the game by it.

use std::ffi::c_void;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use super::user::rights_of;

type Handle = *mut c_void;

/// JOBOBJECT_EXTENDED_LIMIT_INFORMATION: the flags lie after two times of 8 bytes each.
#[repr(C)]
struct Limits {
    times: [u64; 2],
    flags: u32,
    rest: [u32; 31],
}

/// PROCESSENTRY32W.
#[repr(C)]
struct ProcessEntry {
    size: u32,
    usage: u32,
    process: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    name: [u16; 260],
}

const _: () = assert!(size_of::<Limits>() == 144 && size_of::<ProcessEntry>() == 568);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> Handle;
    fn IsProcessInJob(process: Handle, job: Handle, inside: *mut i32) -> i32;
    fn QueryInformationJobObject(
        job: Handle,
        class: u32,
        out: *mut c_void,
        size: u32,
        needed: *mut u32,
    ) -> i32;
    fn OpenProcess(access: u32, inherit: i32, process: u32) -> Handle;
    fn GetProcessTimes(
        process: Handle,
        made: *mut u64,
        ended: *mut u64,
        kernel: *mut u64,
        user: *mut u64,
    ) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, process: u32) -> Handle;
    fn Process32FirstW(snapshot: Handle, entry: *mut ProcessEntry) -> i32;
    fn Process32NextW(snapshot: Handle, entry: *mut ProcessEntry) -> i32;
}

/// JobObjectBasicProcessIdList and JobObjectExtendedLimitInformation.
const PROCESS_IDS: u32 = 3;
const EXTENDED_LIMITS: u32 = 9;
/// JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE.
const ENDS_ALL: u32 = 0x2000;
/// PROCESS_CREATE_PROCESS and PROCESS_QUERY_LIMITED_INFORMATION.
const MAY_BE_A_PARENT: u32 = 0x1080;
/// TH32CS_SNAPPROCESS, and INVALID_HANDLE_VALUE.
const SNAP_PROCESSES: u32 = 2;
const INVALID: usize = usize::MAX;
/// The most processes read of a job, and the words before their ids in the answer (two counts).
const MOST_PROCESSES: usize = 1024;
const COUNTS: usize = 1;
/// How many processes up from the game a parent outside the job is looked for.
const GENERATIONS: usize = 8;

/// Whether the job of this process ends everything in it once it is closed. False without a job.
pub(super) fn ends_all() -> bool {
    let mut inside = 0;
    let mut limits = Limits {
        times: [0; 2],
        flags: 0,
        rest: [0; 31],
    };
    let size = size_of::<Limits>() as u32;
    let none = std::ptr::null_mut();
    // SAFETY: this process's own handle and its own job, and locals of the sizes said.
    unsafe {
        IsProcessInJob(GetCurrentProcess(), none, &mut inside) != 0
            && inside != 0
            && QueryInformationJobObject(
                none,
                EXTENDED_LIMITS,
                (&raw mut limits).cast(),
                size,
                std::ptr::null_mut(),
            ) != 0
            && limits.flags & ENDS_ALL != 0
    }
}

/// The processes in this process's job; none when they cannot all be told.
fn members() -> Option<Vec<u32>> {
    // Two counts of 32 bits each, then the ids.
    let mut list = vec![0usize; COUNTS + MOST_PROCESSES];
    let size = size_of_val(list.as_slice()) as u32;
    // SAFETY: this process's own job, and a list of the size said.
    let told = unsafe {
        QueryInformationJobObject(
            std::ptr::null_mut(),
            PROCESS_IDS,
            list.as_mut_ptr().cast(),
            size,
            std::ptr::null_mut(),
        )
    };
    let count = list[0] >> u32::BITS;
    let ids = list.get(COUNTS..COUNTS + count)?;
    (told != 0).then(|| ids.iter().map(|id| *id as u32).collect())
}

/// Every running process with the one that started it, which may have ended since.
fn parents() -> Vec<(u32, u32)> {
    let mut found = Vec::new();
    // SAFETY: a list of our own, closed as it is dropped; an entry with its size set.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(SNAP_PROCESSES, 0);
        if snapshot as usize == INVALID {
            return found;
        }
        let snapshot = OwnedHandle::from_raw_handle(snapshot);
        let mut entry: ProcessEntry = std::mem::zeroed();
        entry.size = size_of::<ProcessEntry>() as u32;
        let mut more = Process32FirstW(snapshot.as_raw_handle(), &mut entry);
        while more != 0 {
            found.push((entry.process, entry.parent));
            more = Process32NextW(snapshot.as_raw_handle(), &mut entry);
        }
    }
    found
}

/// When a process was made.
///
/// # Safety
/// `process` is a process's handle that may be asked.
unsafe fn made(process: Handle) -> Option<u64> {
    let (mut made, mut other) = (0, [0u64; 3]);
    let [ended, kernel, user] = &mut other;
    // SAFETY: the caller's handle, and locals of a time's size.
    let told = unsafe { GetProcessTimes(process, &mut made, ended, kernel, user) };
    (told != 0).then_some(made)
}

/// The nearest process above this one that is not in its job, to be named as a parent: one that ran
/// before what it started (an id may be another process's by now), of the same user and with the same
/// rights, as a child gets those of its parent. None when there is no such.
pub(super) fn parent_outside() -> Option<OwnedHandle> {
    let (members, parents) = (members()?, parents());
    // SAFETY: this process's own handle.
    let (mut child, ours) = unsafe {
        let own = GetCurrentProcess();
        (made(own)?, rights_of(own)?)
    };
    let mut at = std::process::id();
    for _ in 0..GENERATIONS {
        let (_, parent) = parents.iter().find(|(process, _)| *process == at)?;
        // SAFETY: the handle is checked, and ours from here on.
        let process = unsafe {
            let process = OpenProcess(MAY_BE_A_PARENT, 0, *parent);
            if process.is_null() {
                return None;
            }
            OwnedHandle::from_raw_handle(process)
        };
        // SAFETY: a process's handle that may be asked; held open, its id stays its own.
        let (since, rights) = unsafe {
            (
                made(process.as_raw_handle())?,
                rights_of(process.as_raw_handle())?,
            )
        };
        if since > child {
            return None;
        }
        if !members.contains(parent) {
            return (rights == ours).then_some(process);
        }
        (at, child) = (*parent, since);
    }
    None
}

#[cfg(test)]
#[path = "job_tests.rs"]
mod tests;
