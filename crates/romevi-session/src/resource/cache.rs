// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's files as the server holds them, and the hash that names their version.
use super::*;
use std::collections::BTreeMap;

/// A resource's files as the server holds them.
pub struct CachedResource {
    pub info: ResourceInfo,
    /// Each file's bytes by its path, in path order.
    pub files: BTreeMap<String, Vec<u8>>,
}

/// A name for one version of a set of files: 64 lowercase hex digits that change when any path,
/// any file's length or any file's bytes change.
pub fn version_hash(files: &BTreeMap<String, Vec<u8>>) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"romevi resource files\n");
    for (path, bytes) in files {
        // Each entry is its path's length and path, then the file's length and hash, so no two
        // different sets of files can read the same.
        hasher.update(&(path.len() as u64).to_le_bytes());
        hasher.update(path.as_bytes());
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(blake3::hash(bytes).as_bytes());
    }
    hasher.finalize().to_hex().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_changes_with_any_file() {
        let files: BTreeMap<String, Vec<u8>> = [
            ("client.lua".to_string(), b"print(1)".to_vec()),
            ("data/a.json".to_string(), b"{}".to_vec()),
        ]
        .into();
        let version = version_hash(&files);
        assert!(validate_hash(&version).is_ok());
        assert_eq!(version_hash(&files.clone()), version);

        let mut changed = files.clone();
        changed.get_mut("client.lua").unwrap()[6] = b'2';
        let mut renamed = files.clone();
        let bytes = renamed.remove("data/a.json").unwrap();
        renamed.insert("data/b.json".into(), bytes);
        let mut added = files.clone();
        added.insert("empty.txt".into(), Vec::new());
        let versions = [
            version_hash(&changed),
            version_hash(&renamed),
            version_hash(&added),
            version_hash(&BTreeMap::new()),
        ];
        for other in &versions {
            assert_ne!(*other, version);
        }
    }
}
