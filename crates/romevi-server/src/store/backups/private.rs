// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Files and folders only the server's own user may read, where a system knows such rights: a
//! backup has the players' data and the server's keys in it.

use std::{
    fs::{DirBuilder, File, OpenOptions},
    io::Result,
    path::Path,
};

/// The rights of a folder: its owner alone.
#[cfg(unix)]
const FOLDER: u32 = 0o700;
/// The rights of a file: its owner alone.
#[cfg(unix)]
const FILE: u32 = 0o600;

/// Makes the folder at `path` and those above it that are missing. One that is there keeps its
/// rights: its owner may have given them.
pub(super) fn folder(path: &Path) -> Result<()> {
    let mut making = DirBuilder::new();
    making.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut making, FOLDER);
    making.create(path)
}

/// A new file at `path`, to be written.
pub(super) fn file(path: &Path) -> Result<File> {
    let mut making = OpenOptions::new();
    making.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut making, FILE);
    making.open(path)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn only_the_owner_may_read_them() {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let name = format!("romevi-private-{}", u64::from_le_bytes(random));
        let top = std::env::temp_dir().join(name);
        folder(&top.join("deep")).unwrap();
        file(&top.join("deep/file")).unwrap();
        let rights = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(rights(&top), FOLDER);
        assert_eq!(rights(&top.join("deep")), FOLDER);
        assert_eq!(rights(&top.join("deep/file")), FILE);
        std::fs::remove_dir_all(&top).unwrap();
    }
}
