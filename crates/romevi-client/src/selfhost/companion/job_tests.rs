// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The way out of a launcher's job, with programs that stand in for all three: the launcher is the
//! test itself, the game and ROME VI's program are this test program once more, told by a variable
//! which of the two they are ([`stand_in`]).

use std::ffi::{OsString, c_void};
use std::io::{Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use super::{ENDS_ALL, EXTENDED_LIMITS, Handle, Limits, parent_outside};
use crate::selfhost::companion::program::outliving;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(security: *const c_void, name: *const u16) -> Handle;
    fn SetInformationJobObject(job: Handle, class: u32, value: *const c_void, size: u32) -> i32;
    fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
    fn IsProcessInJob(process: Handle, job: Handle, inside: *mut i32) -> i32;
    fn OpenProcess(access: u32, inherit: i32, process: u32) -> Handle;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
}

/// The variables a stand-in is told by: which it is, and the folder the three leave words in.
const ROLE: &str = "ROMEVI_TEST_STAND_IN";
const FOLDER: &str = "ROMEVI_TEST_FOLDER";
/// The words, each a file: the program runs (with its number), the job is closed, it runs still.
const RUNS: &str = "runs";
const CLOSED: &str = "closed";
const OUTLIVED: &str = "outlived";
/// SYNCHRONIZE and PROCESS_QUERY_LIMITED_INFORMATION; and no end to a wait.
const MAY_BE_WAITED_FOR: u32 = 0x10_1000;
const FOR_EVER: u32 = u32::MAX;

fn leave(folder: &Path, word: &str, text: &str) {
    let part = folder.join(format!("{word}.part"));
    std::fs::write(&part, text).unwrap();
    std::fs::rename(part, folder.join(word)).unwrap();
}

fn wait_for(folder: &Path, word: &str) -> String {
    loop {
        if let Ok(text) = std::fs::read_to_string(folder.join(word)) {
            return text;
        }
        std::thread::yield_now();
    }
}

/// Not a test: what this program does as one of the stand-ins.
#[test]
#[ignore]
fn stand_in() {
    let (Ok(role), Some(folder)) = (std::env::var(ROLE), std::env::var_os(FOLDER)) else {
        return;
    };
    let folder = PathBuf::from(folder);
    if role == "game" {
        // Not before it is in its job.
        std::io::stdin().read_exact(&mut [0]).unwrap();
        let mut environment: Vec<(OsString, OsString)> = std::env::vars_os().collect();
        environment.retain(|(name, _)| name != ROLE);
        environment.push((ROLE.into(), "program".into()));
        let program = std::env::current_exe().unwrap();
        outliving(&program, &arguments(), &environment).unwrap();
        wait_for(&folder, RUNS);
    } else {
        leave(&folder, RUNS, &std::process::id().to_string());
        wait_for(&folder, CLOSED);
        leave(&folder, OUTLIVED, "");
    }
}

fn arguments() -> String {
    let (_, module) = module_path!().split_once("::").unwrap();
    format!("--exact {module}::stand_in --ignored")
}

/// A job with `flags`, as a launcher makes one.
fn job(flags: u32) -> OwnedHandle {
    let limits = Limits {
        times: [0; 2],
        flags,
        rest: [0; 31],
    };
    let size = size_of::<Limits>() as u32;
    // SAFETY: a job of our own, closed as it is dropped, and limits of the size said.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        let set = SetInformationJobObject(job, EXTENDED_LIMITS, (&raw const limits).cast(), size);
        assert_ne!(set, 0);
        OwnedHandle::from_raw_handle(job)
    }
}

fn game(folder: &Path) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args(arguments().split(' '))
        .env(ROLE, "game")
        .env(FOLDER, folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap()
}

/// A launcher puts the game into a job with `flags`, waits for it alone and closes the job: whether
/// the program the game started was in the job, and outlived it.
fn played(name: &str, flags: u32) -> (bool, bool) {
    let folder = std::env::temp_dir().join(format!("romevi-job-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let job = job(flags);
    let mut game = game(&folder);
    // SAFETY: the job's handle and the child's own.
    let put = unsafe { AssignProcessToJobObject(job.as_raw_handle(), game.as_raw_handle()) };
    assert_ne!(put, 0, "{}", std::io::Error::last_os_error());
    game.stdin.take().unwrap().write_all(b".").unwrap();
    assert!(game.wait().unwrap().success());
    let id = wait_for(&folder, RUNS);
    let mut inside = 0;
    // SAFETY: a process that waits for a word not given yet, so its number is its own.
    let program = unsafe {
        let process = OpenProcess(MAY_BE_WAITED_FOR, 0, id.parse().unwrap());
        assert!(!process.is_null());
        assert_ne!(IsProcessInJob(process, job.as_raw_handle(), &mut inside), 0);
        OwnedHandle::from_raw_handle(process)
    };
    drop(job);
    leave(&folder, CLOSED, "");
    // SAFETY: the process's handle. It ends by itself once it read the word, or was ended.
    unsafe { WaitForSingleObject(program.as_raw_handle(), FOR_EVER) };
    let outlived = folder.join(OUTLIVED).exists();
    let _ = std::fs::remove_dir_all(&folder);
    (inside != 0, outlived)
}

#[test]
fn a_job_that_ends_everything_is_left_by_way_of_the_launcher() {
    let (inside, outlived) = played("ends", ENDS_ALL);
    assert!(!inside);
    assert!(outlived);
}

#[test]
fn a_job_that_ends_nothing_is_stayed_in() {
    let (inside, outlived) = played("stays", 0);
    assert!(inside, "its launcher may follow the game by it");
    assert!(outlived);
}

#[test]
fn a_parent_named_is_one_this_process_may_ask() {
    // Whatever runs the tests: the way up is walked without a failure of its own.
    drop(parent_outside());
}
