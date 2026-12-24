// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether the launcher that answers is too old for this framework: one that does not know what a game
//! another launcher started asks of it. The player is told to close it. The framework is often newer than
//! the player's launcher, and works with it: only [`LEAST`] counts, never the version that came with it.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use crate::selfhost::os;

type Handle = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryFullProcessImageNameW(
        process: Handle,
        flags: u32,
        name: *mut u16,
        size: *mut u32,
    ) -> i32;
}

/// The longest path read, in characters.
const PATH_MAX: usize = 1024;
/// The most bytes a program's version information takes.
const INFO_MAX: u32 = 64 * 1024;
/// VS_FIXEDFILEINFO: its first field's value, and the two halves of the file's version in its 4-byte fields.
const FIXED_MARK: u32 = 0xFEEF_04BD;
const VERSION_FIELDS: [usize; 2] = [2, 3];
/// A half's parts are 16 bits each.
const PART_BITS: u32 = 16;

/// A program's version, its four parts in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Version([u16; 4]);

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [major, minor, patch, _] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

/// The first launcher that knows all of the contract (romevi-client `docs/ROMEVI-MOD.md`). Raised only
/// when the contract needs it; the release that publishes such a launcher sets its number here.
const LEAST: Version = Version([2, 99, 5, 0]);

/// The words for the player when a launcher of version `answering` is too old; none when it is not, or
/// says no version.
pub(super) fn objection(answering: Option<Version>) -> Option<String> {
    answering
        .filter(|version| *version < LEAST)
        .map(|version| format!("an older ROME VI ({version}) is open. Close it and try again"))
}

/// The program `process` runs.
///
/// # Safety
/// `process` is a process's handle that may be asked for it.
pub(super) unsafe fn program_of(process: Handle) -> Option<PathBuf> {
    let mut name = [0u16; PATH_MAX];
    let mut size = PATH_MAX as u32;
    // SAFETY: the caller's handle, and a buffer of the size said.
    let told = unsafe { QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut size) };
    (told != 0).then(|| String::from_utf16_lossy(&name[..size as usize]).into())
}

/// The version a program's file says. Asked of kernelbase, not of version.dll: a mod may lie under that
/// name beside the runtime's program.
pub(super) fn version_of(program: &Path) -> Option<Version> {
    type Size = unsafe extern "system" fn(u32, *const u16, *mut u32) -> u32;
    type Read = unsafe extern "system" fn(u32, *const u16, u32, u32, *mut c_void) -> i32;
    type Query =
        unsafe extern "system" fn(*const c_void, *const u16, *mut *const u32, *mut u32) -> i32;
    let export = |name| os::export("kernelbase.dll", name);
    let size = export(c"GetFileVersionInfoSizeExW")?;
    let read = export(c"GetFileVersionInfoExW")?;
    let query = export(c"VerQueryValueW")?;
    let name = os::wide(program.to_str()?);
    let root = os::wide("\\");
    // SAFETY: Windows' exports of these signatures; NUL-terminated names, a buffer of the size said, and
    // fields read only inside what Windows says is there.
    unsafe {
        let size: Size = std::mem::transmute(size);
        let read: Read = std::mem::transmute(read);
        let query: Query = std::mem::transmute(query);
        let bytes = size(0, name.as_ptr(), &mut 0);
        if bytes == 0 || bytes > INFO_MAX {
            return None;
        }
        // In eights, so that it is aligned for its fields.
        let mut info = vec![0u64; (bytes as usize).div_ceil(size_of::<u64>())];
        if read(0, name.as_ptr(), 0, bytes, info.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let (mut fields, mut length) = (std::ptr::null(), 0);
        let found = query(
            info.as_ptr().cast(),
            root.as_ptr(),
            &mut fields,
            &mut length,
        );
        let needed = (VERSION_FIELDS[1] + 1) * size_of::<u32>();
        if found == 0 || (length as usize) < needed || *fields != FIXED_MARK {
            return None;
        }
        let [high, low] = VERSION_FIELDS.map(|field| *fields.add(field));
        let parts = |half: u32| [(half >> PART_BITS) as u16, half as u16];
        let ([a, b], [c, d]) = (parts(high), parts(low));
        Some(Version([a, b, c, d]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launcher_too_old_is_named_and_any_other_is_not() {
        let words = objection(Some(Version([2, 99, 4, 0]))).unwrap();
        assert!(words.contains("2.99.4"), "{words}");
        for known in [Some(LEAST), Some(Version([2, 100, 0, 0])), None] {
            assert_eq!(objection(known), None);
        }
    }

    #[test]
    fn a_running_programs_file_says_its_version() {
        // SAFETY: this process's own handle (-1).
        let own = unsafe { program_of(-1isize as Handle) }.unwrap();
        assert_eq!(own, std::env::current_exe().unwrap());
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        assert!(version_of(&system.join("kernel32.dll")).unwrap() > Version([6, 0, 0, 0]));
        assert_eq!(version_of(&system.join("no such file.exe")), None);
    }
}
