// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Fetching the running resources' assets over a files stream (`ASSETS`, `ASSET`) into the
//! [`AssetCache`]: the index first, then every file the cache lacks, a piece at a time, resumed
//! where an earlier download stopped. A file whose hash does not match is deleted; three in a row
//! stop the download.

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
    #[error("{WRONG_IN_A_ROW} files in a row did not match the hashes the server listed")]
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
    wrong: u32,
}

impl AssetFetch {
    /// What `index` needs that `cache` does not have; each distinct file once.
    pub fn new(index: &AssetIndex, cache: &mut AssetCache) -> Self {
        let mut seen = BTreeSet::new();
        let (mut done, mut total) = (0u64, 0u64);
        let mut wanted = Vec::new();
        for (_, file) in index.files() {
            if !seen.insert(file.hash.clone()) {
                continue;
            }
            total += file.size;
            if cache.has(&file.hash, file.size) {
                done += file.size;
            } else {
                wanted.push((file.hash.clone(), file.size));
            }
        }
        wanted.reverse();
        Self {
            wanted,
            current: None,
            done,
            total,
            wrong: 0,
        }
    }

    /// Bytes the cache has of the total.
    pub fn progress(&self) -> (u64, u64) {
        let current = self.current.as_ref().map_or(0, |(_, _, offset)| *offset);
        (self.done + current, self.total)
    }

    /// Whether nothing is left to fetch.
    pub fn finished(&self) -> bool {
        self.current.is_none() && self.wanted.is_empty()
    }

    /// Fetch one more piece. `true` once everything is in the cache.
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
                if self.wrong >= WRONG_IN_A_ROW {
                    return Err(FetchError::Hashes);
                }
                // Fetched again from the start, after the others.
                self.wanted.insert(0, (hash_, size));
            }
            Err(error) => return Err(error.into()),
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
