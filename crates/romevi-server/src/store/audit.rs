// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A file of who did what, a line each, kept from growing without end: once it is full it takes
//! the name `<file>.old`, in the place of the one before, and a new one begins.
use std::{
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

/// The most bytes of one file.
const FULL: u64 = 1024 * 1024;
/// Who may read it where files have such permissions: the server's own user.
#[cfg(unix)]
const OWNER_ONLY: u32 = 0o600;

/// The file, written by any thread.
#[derive(Debug)]
pub(crate) struct AuditFile {
    path: PathBuf,
    full: u64,
    writing: Mutex<()>,
}

impl AuditFile {
    /// The file at `path`, made with its first line.
    pub(crate) fn at(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            full: FULL,
            writing: Mutex::new(()),
        }
    }

    /// Writes one line; the error is why it could not.
    pub(crate) fn add(&self, line: &str) -> std::io::Result<()> {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let size = std::fs::metadata(&self.path).map_or(0, |file| file.len());
        if size >= self.full {
            std::fs::rename(&self.path, self.path.with_extension("log.old"))?;
        }
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, OWNER_ONLY);
        let mut file = options.open(&self.path)?;
        writeln!(file, "{line}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_file_makes_room_for_a_new_one() {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let name = format!("romevi-audit-{}", u64::from_le_bytes(random));
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let file = AuditFile {
            full: 8,
            ..AuditFile::at(&folder.join("rcon_audit.log"))
        };
        for line in ["one", "two", "three", "four"] {
            file.add(line).unwrap();
        }
        let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
        assert_eq!(read("rcon_audit.log.old"), "one\ntwo\n");
        assert_eq!(read("rcon_audit.log"), "three\nfour\n");
        #[cfg(unix)]
        for name in ["rcon_audit.log.old", "rcon_audit.log"] {
            use std::os::unix::fs::PermissionsExt;
            let about = std::fs::metadata(folder.join(name)).unwrap();
            assert_eq!(about.permissions().mode() & 0o777, OWNER_ONLY, "{name}");
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
