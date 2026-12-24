// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Starting a program that has nothing of the game's but what it is given.

use std::ffi::{OsStr, OsString, c_void};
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
}

/// Start `program` in its folder with `arguments` (plain words, no quotes in them), without a window
/// and with none of this process's open files and pipes: whoever reads the game's output would take a
/// program that holds it for the game. It gets `environment` for its own.
pub(super) fn start(
    program: &Path,
    arguments: &str,
    flags: u32,
    environment: &[(OsString, OsString)],
) -> std::io::Result<()> {
    /// CREATE_NO_WINDOW and CREATE_UNICODE_ENVIRONMENT.
    const ALWAYS: u32 = 0x0800_0400;
    let wide = |text: &OsStr| text.encode_wide().chain([0]).collect::<Vec<u16>>();
    let name = wide(program.as_os_str());
    let folder = wide(program.parent().unwrap_or(program).as_os_str());
    let mut line = OsString::from("\"");
    line.push(program);
    line.push(format!("\" {arguments}"));
    let mut line = wide(&line);
    let mut block: Vec<u16> = Vec::new();
    for (name, value) in environment {
        block.extend(name.encode_wide().chain([u16::from(b'=')]));
        block.extend(value.encode_wide().chain([0]));
    }
    // An empty one ends with two as well.
    block.extend([0, 0]);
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
    // SAFETY: NUL-terminated texts and a block that ends with two, and structures of the sizes Windows expects,
    // all alive through the call; the two handles are ours and closed.
    unsafe {
        let made = CreateProcessW(
            name.as_ptr(),
            line.as_mut_ptr(),
            none,
            none,
            0,
            ALWAYS | flags,
            block.as_ptr().cast(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_starts_with_the_environment_it_is_given() {
        let folder = std::env::temp_dir().join(format!("romevi start {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let system = std::env::var_os("SystemRoot").unwrap();
        let shell = folder.join("shell of ours.exe");
        std::fs::copy(Path::new(&system).join("System32").join("cmd.exe"), &shell).unwrap();
        let environment = [
            ("SystemRoot".into(), system),
            ("TOLD".into(), "word".into()),
        ];
        // It says what it was told where it was started, and is done when the file has its name.
        let line = "/c echo %TOLD%-%PATHEXT%-%ROMEVI_NOT_TOLD%>made.part&ren made.part made.txt";
        start(&shell, line, 0, &environment).unwrap();
        let made = folder.join("made.txt");
        let said = std::iter::repeat_with(|| {
            std::thread::yield_now();
            std::fs::read_to_string(&made).ok()
        });
        let said = said.flatten().next().unwrap();
        assert!(said.starts_with("word-"), "{said}");
        assert!(said.contains("%ROMEVI_NOT_TOLD%"), "{said}");
        assert!(start(&folder.join("none.exe"), "", 0, &[]).is_err());
        // The shell may still be ending.
        let _ = std::fs::remove_dir_all(&folder);
    }
}
