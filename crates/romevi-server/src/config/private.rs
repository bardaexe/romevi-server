// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The log's files, the panel's own and the profiler's recordings: read by the server's user
//! alone, where files have such permissions.
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
};

/// The server's user alone enters a folder, and reads and writes a file.
#[cfg(unix)]
const FOLDER: u32 = 0o700;
#[cfg(unix)]
const FILE: u32 = 0o600;

/// Makes the folder `path`, and those above it that are missing. One that is there is closed to
/// others too; a disk that knows no such permissions keeps what it has.
pub(crate) fn folder(path: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, FOLDER);
    builder.create(path)?;
    #[cfg(unix)]
    let _ = fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(FOLDER));
    Ok(())
}

/// How a file is opened: a new one is the server's user's alone.
pub(crate) fn options() -> OpenOptions {
    #[cfg_attr(not(unix), expect(unused_mut, reason = "only unix sets the mode"))]
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, FILE);
    options
}

/// Writes `bytes` as the file at `path`.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = options();
    let mut file = options.write(true).create(true).truncate(true).open(path)?;
    file.write_all(bytes)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn others_read_neither_the_folder_nor_a_file() {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let name = format!("romevi-private-{:x}", u64::from_le_bytes(random));
        let root = std::env::temp_dir().join(name);
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, PermissionsExt::from_mode(0o755)).unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        folder(&root).unwrap();
        folder(&root.join("one/two")).unwrap();
        write(&root.join("one/two/file"), b"text").unwrap();
        for (path, wanted) in [
            ("", FOLDER),
            ("one", FOLDER),
            ("one/two", FOLDER),
            ("one/two/file", FILE),
        ] {
            assert_eq!(mode(&root.join(path)), wanted, "{path}");
        }
        fs::remove_dir_all(&root).unwrap();
    }
}
