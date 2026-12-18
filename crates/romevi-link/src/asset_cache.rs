// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Streamed assets kept on the player's disk: every file under its BLAKE3 hash
//! (`<home>/assets/blobs/<first two hex>/<hash>`), shared by every server, downloaded once and
//! resumed where it stopped.
//!
//! Nothing a server says is ever joined to a folder: a file is stored by its hash (64 hex
//! digits, checked), and placed for the game under a checked leaf name. A file is hashed in full
//! when it arrives and again before it reaches the game whenever its size or time differ from
//! what was recorded, so a tampered cache never reaches the game unseen. Links and other
//! reparse points are never written through.

use romevi_session::assets::limits::MAX_ASSET_FILE;
use romevi_session::assets::name::check_leaf;
use romevi_session::assets::state::Failure;
use romevi_session::resource::validate_hash;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

/// The folder under the player's home the assets are kept in.
pub const FOLDER: &str = "assets";
/// The folder of the files by hash, under [`FOLDER`].
const BLOBS: &str = "blobs";
/// The record of what is kept, under [`BLOBS`].
const RECORD: &str = "index.json";
/// How many hex digits of a hash name the folder a file is kept in.
const SHARD_DIGITS: usize = 2;
/// How many hex digits of a hash name the folder a file is placed in for the game.
pub const MOUNT_DIGITS: usize = 16;
/// How much of a file is read at a time while hashing.
const READ_BLOCK: usize = 1024 * 1024;

/// Why the cache could not keep or give a file.
#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    #[error("the disk: {0}")]
    Io(#[from] std::io::Error),
    #[error("a file did not match the hash the server listed")]
    Hash,
    #[error("a link or another reparse point is in the way; nothing is written through it")]
    Link,
    #[error("a name or a size is not one the format allows")]
    Rule,
}

impl CacheError {
    /// What the server is told.
    pub fn failure(&self) -> Failure {
        match self {
            CacheError::Io(_) => Failure::Disk,
            CacheError::Hash => Failure::Hash,
            CacheError::Link | CacheError::Rule => Failure::Limit,
        }
    }
}

/// What was recorded of a kept file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    size: u64,
    /// Its modification time when it was last hashed, in nanoseconds since 1970.
    modified: u128,
    /// When it was last given to a game, in seconds since 1970: the least recently used go
    /// first when the cache is over its size.
    used: u64,
}

/// The assets kept under one home folder.
pub struct AssetCache {
    blobs: PathBuf,
    record: BTreeMap<String, Kept>,
}

fn nanos(time: SystemTime) -> u128 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos())
}

fn seconds_now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Refuse a path that is a link or another reparse point (it may already not exist).
fn plain(path: &Path) -> Result<(), CacheError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(CacheError::Link),
        _ => Ok(()),
    }
}

/// The BLAKE3 hash of a file, read a block at a time.
pub fn hash_file(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut block = vec![0u8; READ_BLOCK];
    loop {
        let read = file.read(&mut block)?;
        if read == 0 {
            return Ok(hasher.finalize().to_hex().to_string());
        }
        hasher.update(&block[..read]);
    }
}

impl AssetCache {
    /// The cache under the player's `home`, made if it is missing.
    pub fn new(home: &Path) -> Result<Self, CacheError> {
        let folder = home.join(FOLDER);
        plain(&folder)?;
        let blobs = folder.join(BLOBS);
        plain(&blobs)?;
        fs::create_dir_all(&blobs)?;
        let record = fs::read(blobs.join(RECORD))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Ok(Self { blobs, record })
    }

    /// Where the file of `hash` is kept (the hash is checked first).
    fn path(&self, hash: &str) -> Result<PathBuf, CacheError> {
        validate_hash(hash).map_err(|_| CacheError::Rule)?;
        Ok(self.blobs.join(&hash[..SHARD_DIGITS]).join(hash))
    }

    /// Where the part of `hash` being downloaded is kept.
    fn part(&self, hash: &str) -> Result<PathBuf, CacheError> {
        Ok(self.path(hash)?.with_extension("part"))
    }

    /// Whether the file of `hash`, of `size` bytes, is kept and still what was recorded (a
    /// kept file whose size or time changed is hashed again).
    pub fn has(&mut self, hash: &str, size: u64) -> bool {
        self.verified(hash, size).is_ok()
    }

    /// The kept file of `hash`, checked as [`Self::has`] says, for the game.
    pub fn verified(&mut self, hash: &str, size: u64) -> Result<PathBuf, CacheError> {
        let path = self.path(hash)?;
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(CacheError::Link);
        }
        if meta.len() != size {
            return Err(CacheError::Hash);
        }
        let modified = nanos(meta.modified()?);
        let recorded = self
            .record
            .get(hash)
            .is_some_and(|kept| kept.size == size && kept.modified == modified);
        if !recorded {
            if hash_file(&path)? != hash {
                let _ = fs::remove_file(&path);
                self.record.remove(hash);
                return Err(CacheError::Hash);
            }
            self.keep(hash, size, modified);
        }
        if let Some(kept) = self.record.get_mut(hash) {
            kept.used = seconds_now();
        }
        Ok(path)
    }

    fn keep(&mut self, hash: &str, size: u64, modified: u128) {
        self.record.insert(
            hash.to_owned(),
            Kept {
                size,
                modified,
                used: seconds_now(),
            },
        );
    }

    /// Where a download of `hash` (of `size` bytes) resumes: the bytes already in its part.
    pub fn resume_at(&self, hash: &str, size: u64) -> Result<u64, CacheError> {
        let part = self.part(hash)?;
        plain(&part)?;
        match fs::metadata(&part) {
            Ok(meta) if meta.len() <= size => Ok(meta.len()),
            Ok(_) => {
                fs::remove_file(&part)?;
                Ok(0)
            }
            Err(_) => Ok(0),
        }
    }

    /// Add `bytes` at `offset` of the part of `hash`. The offset must be where the part ends:
    /// a server cannot make the cache write anywhere else.
    pub fn append(
        &self,
        hash: &str,
        size: u64,
        offset: u64,
        bytes: &[u8],
    ) -> Result<(), CacheError> {
        if size > MAX_ASSET_FILE || offset + bytes.len() as u64 > size {
            return Err(CacheError::Rule);
        }
        let part = self.part(hash)?;
        plain(&part)?;
        if let Some(folder) = part.parent() {
            plain(folder)?;
            fs::create_dir_all(folder)?;
        }
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&part)?;
        if file.metadata()?.len() != offset {
            return Err(CacheError::Rule);
        }
        file.write_all(bytes)?;
        Ok(())
    }

    /// The part of `hash` is whole: hash it, and keep it under its hash if it matches (a part
    /// that does not is deleted).
    pub fn finish(&mut self, hash: &str, size: u64) -> Result<PathBuf, CacheError> {
        let part = self.part(hash)?;
        plain(&part)?;
        let meta = fs::metadata(&part)?;
        if meta.len() != size || hash_file(&part)? != hash {
            let _ = fs::remove_file(&part);
            return Err(CacheError::Hash);
        }
        let path = self.path(hash)?;
        plain(&path)?;
        fs::rename(&part, &path)?;
        let modified = nanos(fs::metadata(&path)?.modified()?);
        self.keep(hash, size, modified);
        Ok(path)
    }

    /// Write down what is kept (the record is a shortcut; losing it costs a hash, never a file).
    pub fn save(&self) -> Result<(), CacheError> {
        let file = self.blobs.join(RECORD);
        plain(&file)?;
        let bytes = serde_json::to_vec(&self.record).map_err(|_| CacheError::Rule)?;
        let partial = file.with_extension("json.part");
        fs::write(&partial, bytes)?;
        fs::rename(&partial, &file)?;
        Ok(())
    }

    /// Every kept byte.
    pub fn size(&self) -> u64 {
        self.record.values().map(|kept| kept.size).sum()
    }

    /// Delete the least recently used files until the cache weighs at most `limit` bytes,
    /// never one of `pinned` (files a running game holds).
    pub fn evict(&mut self, limit: u64, pinned: &BTreeSet<String>) -> Result<u64, CacheError> {
        let mut by_use: Vec<(u64, String, u64)> = self
            .record
            .iter()
            .filter(|(hash, _)| !pinned.contains(*hash))
            .map(|(hash, kept)| (kept.used, hash.clone(), kept.size))
            .collect();
        by_use.sort();
        let (mut total, mut freed) = (self.size(), 0u64);
        for (_, hash, size) in by_use {
            if total <= limit {
                break;
            }
            let path = self.path(&hash)?;
            if fs::remove_file(&path).is_ok() || !path.exists() {
                self.record.remove(&hash);
                total -= size;
                freed += size;
            }
        }
        Ok(freed)
    }

    /// Place the kept file of `hash` for the game under `leaf` (checked) in its own folder of
    /// `mount_root` (`<mount_root>/<first 16 hex of the hash>/<leaf>`): a hard link, or a copy
    /// where a link cannot be made. A changed file is a new folder, so the game never reads
    /// another version under the same path.
    pub fn place(
        &mut self,
        hash: &str,
        size: u64,
        leaf: &str,
        mount_root: &Path,
    ) -> Result<PathBuf, CacheError> {
        check_leaf(leaf).map_err(|_| CacheError::Rule)?;
        let source = self.verified(hash, size)?;
        plain(mount_root)?;
        let folder = mount_root.join(&hash[..MOUNT_DIGITS]);
        plain(&folder)?;
        fs::create_dir_all(&folder)?;
        let target = folder.join(leaf);
        plain(&target)?;
        if let Ok(meta) = fs::metadata(&target) {
            if meta.len() == size && hash_file(&target)? == hash {
                return Ok(target);
            }
            fs::remove_file(&target)?;
        }
        if fs::hard_link(&source, &target).is_err() {
            fs::copy(&source, &target)?;
        }
        Ok(target)
    }
}
