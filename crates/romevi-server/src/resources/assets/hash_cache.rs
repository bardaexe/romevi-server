// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The asset files' hashes, kept between starts so a restart does not hash gigabytes again.
//! An entry is only a shortcut: it counts while the file's size and modification time are what
//! they were, and a file that changed is hashed again.

use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// The file the hashes are kept in, beside the server's databases.
pub(crate) const FILE: &str = "asset-hashes.json";
/// How much of a file is read at a time while hashing.
const READ_BLOCK: usize = 1024 * 1024;

/// One file's hash, and what the file was when it was taken.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    size: u64,
    /// Nanoseconds since 1970.
    modified: u128,
    hash: String,
}

/// The hashes by path, and where they are kept (none in tests).
#[derive(Debug, Default)]
pub(crate) struct HashCache {
    file: Option<PathBuf>,
    entries: BTreeMap<String, Entry>,
    changed: bool,
}

/// A file's modification time in nanoseconds since 1970 (0 before or when unknown).
pub(crate) fn nanos(time: SystemTime) -> u128 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos())
}

impl HashCache {
    /// The cache kept in `folder` (read now; a missing or unreadable file is an empty cache).
    pub(crate) fn open(folder: &Path) -> Self {
        let file = folder.join(FILE);
        let entries = fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            file: Some(file),
            entries,
            changed: false,
        }
    }

    /// The BLAKE3 hash of the file at `path` (canonical), `size` bytes modified at `modified`:
    /// from the cache when it still holds, else read and hashed a block at a time.
    pub(crate) fn hash(
        &mut self,
        path: &Path,
        size: u64,
        modified: SystemTime,
    ) -> std::io::Result<String> {
        let key = path.to_string_lossy().into_owned();
        let modified = nanos(modified);
        if let Some(entry) = self.entries.get(&key)
            && entry.size == size
            && entry.modified == modified
        {
            return Ok(entry.hash.clone());
        }
        let hash = hash_file(path)?;
        self.entries.insert(
            key,
            Entry {
                size,
                modified,
                hash: hash.clone(),
            },
        );
        self.changed = true;
        Ok(hash)
    }

    /// Keep only the entries of `paths` (files still served), and write the cache if it changed.
    pub(crate) fn save(&mut self, paths: &[PathBuf]) {
        let keep: std::collections::BTreeSet<String> = paths
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        let before = self.entries.len();
        self.entries.retain(|path, _| keep.contains(path));
        self.changed |= self.entries.len() != before;
        let Some(file) = &self.file else {
            return;
        };
        if !self.changed {
            return;
        }
        match serde_json::to_vec(&self.entries) {
            Ok(bytes) => {
                let partial = file.with_extension("json.part");
                if fs::write(&partial, bytes)
                    .and_then(|()| fs::rename(&partial, file))
                    .is_ok()
                {
                    self.changed = false;
                } else {
                    warn!(
                        "resource",
                        "the asset hashes could not be kept in {}",
                        file.display()
                    );
                }
            }
            Err(_) => warn!("resource", "the asset hashes could not be written"),
        }
    }
}

/// The BLAKE3 hash of a file, read a block at a time (never the whole file in memory).
pub(crate) fn hash_file(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut block = vec![0u8; READ_BLOCK];
    loop {
        let read = file.read(&mut block)?;
        if read == 0 {
            break;
        }
        hasher.update(&block[..read]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_hash_counts_until_the_file_changes() {
        let folder = std::env::temp_dir().join(format!(
            "romevi-hash-cache-{}-{}",
            std::process::id(),
            crate::app::hub::wall_clock()
        ));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("a.ztd");
        fs::write(&path, b"one").unwrap();
        let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1);
        let mut cache = HashCache::open(&folder);
        let first = cache.hash(&path, 3, time).unwrap();
        assert_eq!(first, romevi_session::resource::hash(b"one"));
        cache.save(std::slice::from_ref(&path));
        // Kept: the same size and time give the kept hash without reading the file.
        fs::write(&path, b"two").unwrap();
        let mut reopened = HashCache::open(&folder);
        assert_eq!(reopened.hash(&path, 3, time).unwrap(), first);
        // A different time reads it again.
        let later = time + std::time::Duration::from_secs(1);
        assert_eq!(
            reopened.hash(&path, 3, later).unwrap(),
            romevi_session::resource::hash(b"two")
        );
        // Files no longer served are forgotten.
        reopened.save(&[]);
        assert!(HashCache::open(&folder).entries.is_empty());
        fs::remove_dir_all(&folder).unwrap();
    }
}
