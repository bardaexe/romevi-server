// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The room on the disk of the backups: a full disk stops the server's own databases, so some of
//! it always stays free.

use super::size;
use crate::config::shown;
use anyhow::bail;
use std::path::Path;

/// What stays free on a disk: enough for the server's databases and logs to go on.
pub(super) const RESERVE: u64 = 1024 * 1024 * 1024;

/// An error when `needed` more bytes in `folder` would leave less than `reserve` free there. A
/// disk that does not say how much is free is not held against anyone.
pub(super) fn ensure(folder: &Path, needed: u64, reserve: u64) -> anyhow::Result<()> {
    let there = folder.ancestors().find(|folder| folder.is_dir());
    let Some(free) = free(there.unwrap_or(Path::new("."))) else {
        debug!(
            "server",
            "how much is free in {} is not known",
            shown(folder)
        );
        return Ok(());
    };
    if free < needed.saturating_add(reserve) {
        bail!(
            "there is too little room on the disk of {}: {} are free, about {} are needed, and {} always stay free for the server. Remove backups you no longer need (backup list, backup remove), or name a folder on another disk under [backups]",
            shown(folder),
            size(free),
            size(needed),
            size(reserve)
        );
    }
    Ok(())
}

/// The bytes the server's user may still write on the disk of `folder`.
#[cfg(windows)]
#[allow(unsafe_code)]
fn free(folder: &Path) -> Option<u64> {
    use std::{os::windows::ffi::OsStrExt, ptr::null_mut};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            folder: *const u16,
            available: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }
    let wide: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut available = 0;
    // SAFETY: `wide` ends in a zero and lives through the call, `available` is a live local of
    // the width Windows writes, and the other two may be null.
    let answered =
        unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &raw mut available, null_mut(), null_mut()) };
    (answered != 0).then_some(available)
}

#[cfg(unix)]
fn free(folder: &Path) -> Option<u64> {
    let disk = rustix::fs::statvfs(folder).ok()?;
    Some(disk.f_bavail.saturating_mul(disk.f_frsize))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backup_that_would_fill_the_disk_is_refused() {
        let folder = std::env::temp_dir().join("romevi-not-there-yet");
        assert!(free(&std::env::temp_dir()).is_some_and(|free| free > 0));
        assert!(ensure(&folder, 0, 0).is_ok());
        let error = ensure(&folder, 0, u64::MAX).unwrap_err().to_string();
        assert!(error.contains("too little room"), "{error}");
        assert!(ensure(&folder, u64::MAX, 1).is_err());
    }
}
