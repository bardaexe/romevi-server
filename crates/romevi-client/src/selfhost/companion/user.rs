// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pipe a launcher of this Windows user answers on. Any user of this PC may make a pipe of that
//! name first, and the line says how the game was started: it is sent only to a program of the same
//! user, which may not act as the game.

use std::ffi::c_void;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::time::Duration;

use super::{older, program};
use crate::platform::companion::{Answer, read};

type Handle = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> Handle;
    fn OpenProcess(access: u32, inherit: i32, process: u32) -> Handle;
    fn CloseHandle(handle: Handle) -> i32;
    fn LocalFree(memory: Handle) -> Handle;
    fn GetNamedPipeServerProcessId(pipe: Handle, process: *mut u32) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
    fn GetTokenInformation(
        token: Handle,
        class: u32,
        out: *mut c_void,
        size: u32,
        needed: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: *const c_void, text: *mut *mut u16) -> i32;
}

/// PROCESS_QUERY_LIMITED_INFORMATION, TOKEN_QUERY, and the classes TokenUser and
/// TokenIntegrityLevel, whose answers both begin with the pointer to an id.
const ASK_PROCESS: u32 = 0x1000;
const ASK_TOKEN: u32 = 0x8;
const TOKEN_USER: u32 = 1;
const TOKEN_INTEGRITY: u32 = 25;
/// SECURITY_IDENTIFICATION: the other end learns who asks, and cannot act as them.
const IDENTIFICATION: u32 = 0x1_0000;
/// The bytes a user's id with its header takes at the most, in eights: the header (16) and the
/// longest id (68).
const USER_WORDS: usize = 16;
/// The longest id read, in characters.
const SID_MAX: usize = 256;
/// The longest answer read.
const ANSWER_MAX: u64 = 64 * 1024;
/// ERROR_PIPE_BUSY, and how often and how soon again a busy pipe is tried.
const PIPE_BUSY: i32 = 231;
const TRIES: usize = 20;
const BUSY_WAIT: Duration = Duration::from_millis(50);

/// The user a process runs as, and with which rights (an administrator's program has more than the
/// same user's others).
///
/// # Safety
/// `process` is a process's handle that may be asked for its token.
pub(super) unsafe fn rights_of(process: Handle) -> Option<(String, String)> {
    // SAFETY: the caller's promise.
    unsafe { Some((user_of(process)?, id_of(process, TOKEN_INTEGRITY)?)) }
}

/// The id of the user a process runs as (`S-1-5-21-...`).
///
/// # Safety
/// As [`rights_of`].
unsafe fn user_of(process: Handle) -> Option<String> {
    // SAFETY: the caller's promise.
    unsafe { id_of(process, TOKEN_USER) }
}

/// The id a process's token names for `class`.
///
/// # Safety
/// As [`rights_of`]; the answer for `class` begins with the pointer to an id.
unsafe fn id_of(process: Handle, class: u32) -> Option<String> {
    let mut token = std::ptr::null_mut();
    // In eights, so that it is aligned for the header's pointer.
    let mut user = [0u64; USER_WORDS];
    let size = size_of_val(&user) as u32;
    let mut needed = 0;
    // SAFETY: the caller's handle, and locals of the sizes said; the token is ours and closed.
    unsafe {
        if OpenProcessToken(process, ASK_TOKEN, &mut token) == 0 {
            return None;
        }
        let out = user.as_mut_ptr().cast();
        let got = GetTokenInformation(token, class, out, size, &mut needed);
        CloseHandle(token);
        if got == 0 {
            return None;
        }
        // It begins with the pointer to the id, which lies in the same buffer.
        let sid = user.as_ptr().cast::<*const c_void>().read();
        let mut text = std::ptr::null_mut();
        if ConvertSidToStringSidW(sid, &mut text) == 0 {
            return None;
        }
        let length = (0..SID_MAX).take_while(|&at| *text.add(at) != 0).count();
        let sid = String::from_utf16(std::slice::from_raw_parts(text, length)).ok();
        LocalFree(text.cast());
        sid
    }
}

fn own_user() -> Option<String> {
    // SAFETY: this process's own handle.
    unsafe { user_of(GetCurrentProcess()) }
}

/// The name of the pipe this user's launcher answers on.
pub(super) fn launcher_pipe() -> Option<String> {
    Some(format!(r"\\.\pipe\romevi-launcher-{}", own_user()?))
}

/// Why the program at the other end of `pipe` is not asked, in words for the player: it is another
/// user's, or a launcher that is too old.
fn objection(pipe: &File) -> Option<String> {
    let mut server = 0;
    // SAFETY: an open pipe's handle; the process's handle is ours and closed.
    let (user, answering) = unsafe {
        let asked = GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut server) != 0;
        let process = match asked {
            true => OpenProcess(ASK_PROCESS, 0, server),
            false => std::ptr::null_mut(),
        };
        if process.is_null() {
            (None, None)
        } else {
            let told = (user_of(process), older::program_of(process));
            CloseHandle(process);
            told
        }
    };
    if user.is_none() || user != own_user() {
        return Some("the program that answers is another user's".into());
    }
    let answering = answering.as_deref();
    older::objection(answering.and_then(older::version_of))
        .or_else(|| program::objection(answering))
}

fn connect(pipe: &str) -> Option<File> {
    for _ in 0..TRIES {
        let opened = File::options()
            .read(true)
            .write(true)
            .security_qos_flags(IDENTIFICATION)
            .open(pipe);
        match opened {
            Ok(file) => return Some(file),
            Err(error) if error.raw_os_error() == Some(PIPE_BUSY) => std::thread::sleep(BUSY_WAIT),
            Err(_) => return None,
        }
    }
    None
}

/// Send `line` on `pipe` and read the answer.
pub(super) fn ask(pipe: &str, line: &str) -> Answer {
    let Some(mut file) = connect(pipe) else {
        return Answer::Nobody;
    };
    if let Some(why) = objection(&file) {
        return Answer::Refused(why);
    }
    let mut answer = String::new();
    let asked = file
        .write_all(format!("{line}\n").as_bytes())
        .and_then(|()| BufReader::new(file.take(ANSWER_MAX)).read_line(&mut answer));
    match asked {
        Ok(_) if answer.ends_with('\n') => read(answer.trim_end()),
        // It ended while it was asked: as if it had not been there.
        _ => Answer::Nobody,
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::io::FromRawHandle;

    use super::*;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateNamedPipeW(
            name: *const u16,
            open: u32,
            mode: u32,
            most: u32,
            out: u32,
            incoming: u32,
            timeout: u32,
            security: *const c_void,
        ) -> Handle;
        fn ConnectNamedPipe(pipe: Handle, overlapped: *mut c_void) -> i32;
    }

    /// PIPE_ACCESS_DUPLEX.
    const BOTH_WAYS: u32 = 3;
    const BUFFER: u32 = 4096;

    #[test]
    fn a_line_is_asked_of_this_users_program_and_nobody_is_nobody() {
        let name = format!(r"\\.\pipe\romevi-test-{}", std::process::id());
        assert_eq!(ask(&name, "{}"), Answer::Nobody);
        let wide = crate::selfhost::os::wide(&name);
        let none = std::ptr::null();
        // SAFETY: a NUL-terminated name, no security of its own; the handle is the file's from here.
        let server = unsafe {
            let pipe = CreateNamedPipeW(wide.as_ptr(), BOTH_WAYS, 0, 1, BUFFER, BUFFER, 0, none);
            File::from_raw_handle(pipe)
        };
        let answering = std::thread::spawn(move || {
            // SAFETY: the pipe just made; a client that is there already is as good.
            unsafe { ConnectNamedPipe(server.as_raw_handle(), std::ptr::null_mut()) };
            let mut reader = BufReader::new(server);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let answer = "{\"ok\":false,\"error\":\"Not now.\"}\n";
            reader.get_mut().write_all(answer.as_bytes()).unwrap();
            // Until the other end has read it and gone.
            let _ = reader.read_line(&mut String::new());
            line
        });
        assert_eq!(ask(&name, "a line"), Answer::Refused("Not now.".into()));
        assert_eq!(answering.join().unwrap(), "a line\n");
        assert!(
            launcher_pipe()
                .unwrap()
                .contains(r"\romevi-launcher-S-1-5-")
        );
    }
}
