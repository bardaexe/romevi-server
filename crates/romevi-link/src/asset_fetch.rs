// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Fetching the running resources' assets over a files stream (`ASSETS`, `ASSET`) into the
//! [`AssetCache`]: the index first, then every file the cache lacks, a piece at a time, resumed
//! where an earlier download stopped. A file whose hash does not match is deleted and not asked for
//! again in the same download, so that one never brings more than [`AssetFetch::missing`] said;
//! three in a row stop it.

use crate::asset_cache::{AssetCache, CacheError};
use romevi_session::assets::AssetIndex;
use romevi_session::assets::state::Failure;
use romevi_session::resource::hash;
use romevi_session::{Duplex, Error, Files};
use std::collections::BTreeSet;

/// How many files in a row may fail their hash before a download stops.
pub const WRONG_IN_A_ROW: u32 = 3;

/// Why a fetch stopped.
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error(transparent)]
    Session(#[from] Error),
    #[error(transparent)]
    Cache(#[from] CacheError),
    #[error("files did not match the hashes the server listed")]
    Hashes,
}

impl FetchError {
    /// What the server is told; a lost connection is not a refusal.
    pub fn failure(&self) -> Option<Failure> {
        match self {
            FetchError::Session(_) => None,
            FetchError::Cache(error) => Some(error.failure()),
            FetchError::Hashes => Some(Failure::Hash),
        }
    }
}

/// The asset index the server serves now, with its hash; none when no resource streams any.
pub fn fetch_index<S: Duplex>(
    files: &mut Files<S>,
) -> Result<Option<(String, AssetIndex)>, FetchError> {
    let Some(entry) = files.assets()? else {
        return Ok(None);
    };
    let size = entry.size as u64;
    let mut bytes = Vec::with_capacity(entry.size);
    while (bytes.len() as u64) < size {
        let piece = files.asset_chunk(&entry.hash, size, bytes.len() as u64)?;
        bytes.extend_from_slice(&piece);
    }
    if hash(&bytes) != entry.hash {
        return Err(FetchError::Session(Error::BadFrame));
    }
    Ok(Some((entry.hash, AssetIndex::parse(&bytes)?)))
}

/// A download of what the cache lacks of an index.
#[derive(Debug)]
pub struct AssetFetch {
    /// Files still to fetch, the next last.
    wanted: Vec<(String, u64)>,
    /// The file being fetched, and where it is.
    current: Option<(String, u64, u64)>,
    done: u64,
    total: u64,
    /// Bytes the server still has to send for all of it, and in how many files, at the start.
    missing: (u64, usize),
    /// Bytes the server sent.
    received: u64,
    /// Files that did not match their hash: in a row, and in all.
    wrong: u32,
    left_out: u32,
}

impl AssetFetch {
    /// What `index` needs that `cache` does not have; each distinct file once.
    pub fn new(index: &AssetIndex, cache: &mut AssetCache) -> Self {
        let mut seen = BTreeSet::new();
        let (mut done, mut total) = (0u64, 0u64);
        let (mut wanted, mut missing) = (Vec::new(), 0u64);
        for (_, file) in index.files() {
            if !seen.insert(file.hash.clone()) {
                continue;
            }
            total += file.size;
            if cache.has(&file.hash, file.size) {
                done += file.size;
            } else {
                let there = cache.resume_at(&file.hash, file.size).unwrap_or(0);
                missing += file.size - there;
                wanted.push((file.hash.clone(), file.size));
            }
        }
        wanted.reverse();
        Self {
            missing: (missing, wanted.len()),
            received: 0,
            wanted,
            current: None,
            done,
            total,
            wrong: 0,
            left_out: 0,
        }
    }

    /// Bytes the cache has of the total.
    pub fn progress(&self) -> (u64, u64) {
        let current = self.current.as_ref().map_or(0, |(_, _, offset)| *offset);
        (self.done + current, self.total)
    }

    /// The bytes this download asks the server for at most, and in how many files: less than the
    /// files' sizes where a part of one is here already.
    pub fn missing(&self) -> (u64, usize) {
        self.missing
    }

    /// The bytes the server sent for it so far.
    pub fn received(&self) -> u64 {
        self.received
    }

    /// Whether nothing is left to fetch.
    pub fn finished(&self) -> bool {
        self.current.is_none() && self.wanted.is_empty()
    }

    /// Fetch one more piece. `true` once everything is in the cache; [`FetchError::Hashes`] at the end
    /// when a file was left out for its hash.
    pub fn step<S: Duplex>(
        &mut self,
        cache: &mut AssetCache,
        files: &mut Files<S>,
    ) -> Result<bool, FetchError> {
        let (hash_, size, offset) = match self.current.take() {
            Some(current) => current,
            None => match self.wanted.pop() {
                Some((hash_, size)) => {
                    let offset = cache.resume_at(&hash_, size)?;
                    (hash_, size, offset)
                }
                None => return Ok(true),
            },
        };
        let offset = if offset < size {
            let piece = files.asset_chunk(&hash_, size, offset)?;
            self.received += piece.len() as u64;
            cache.append(&hash_, size, offset, &piece)?;
            offset + piece.len() as u64
        } else {
            offset
        };
        if offset < size {
            self.current = Some((hash_, size, offset));
            return Ok(false);
        }
        match cache.finish(&hash_, size) {
            Ok(_) => {
                self.wrong = 0;
                self.done += size;
            }
            Err(CacheError::Hash) => {
                self.wrong += 1;
                self.left_out += 1;
                if self.wrong >= WRONG_IN_A_ROW {
                    return Err(FetchError::Hashes);
                }
            }
            Err(error) => return Err(error.into()),
        }
        if self.finished() && self.left_out > 0 {
            return Err(FetchError::Hashes);
        }
        Ok(self.finished())
    }

    /// Fetch everything in one go (tests, tools).
    pub fn run<S: Duplex>(
        &mut self,
        cache: &mut AssetCache,
        files: &mut Files<S>,
    ) -> Result<(), FetchError> {
        while !self.step(cache, files)? {}
        Ok(())
    }
}
