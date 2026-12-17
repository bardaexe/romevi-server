// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The asset index: every file the running resources stream, with its kind, size and BLAKE3
//! hash, as one JSON document. A game reads it from the server (`ASSETS`), downloads what its
//! cache lacks by hash (`ASSET`), and gives the game what this build registers.

use super::kind::Kind;
use super::limits::{
    MAX_ASSET_FILE, MAX_ASSET_FILES, MAX_ASSET_INDEX, MAX_ASSET_RESOURCE, MAX_ASSET_TOTAL,
};
use super::name::{check_as, check_data_path, check_stream_path, stem};
use crate::Error;
use crate::resource::{check_name, validate_hash};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Every streamed file of the running resources.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetIndex {
    pub resources: Vec<ResourceAssets>,
}

/// One resource's streamed files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceAssets {
    pub name: String,
    pub files: Vec<AssetFile>,
}

/// One streamed file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetFile {
    /// Its path in the resource, `/`-separated: `stream/...` for an asset, any other folder
    /// for a data file.
    pub path: String,
    pub kind: Kind,
    pub size: u64,
    /// BLAKE3, 64 lowercase hex digits.
    pub hash: String,
    /// The author listed it in `replace`: it may stand in for a stock asset of its name.
    #[serde(default, skip_serializing_if = "is_false")]
    pub replace: bool,
    /// For a data file: the game's name it stands in for, lowercase.
    #[serde(default, rename = "as", skip_serializing_if = "Option::is_none")]
    pub game_name: Option<String>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl AssetFile {
    /// The file's name, as the game will know it (`garage_shelf.zdr`).
    pub fn leaf(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// The lowercase extension.
    pub fn extension(&self) -> String {
        self.leaf()
            .rsplit_once('.')
            .map_or(String::new(), |(_, extension)| {
                extension.to_ascii_lowercase()
            })
    }

    /// What two files of one server may not both claim with different content: the extension
    /// and the stem for an asset, the game name for a data file.
    pub fn game_key(&self) -> String {
        match &self.game_name {
            Some(name) => format!("as:{name}"),
            None => format!("{}:{}", self.extension(), stem(self.leaf())),
        }
    }

    /// Check the file on its own.
    pub fn check(&self) -> Result<(), Error> {
        validate_hash(&self.hash)?;
        if self.size == 0 || self.size > MAX_ASSET_FILE {
            return Err(Error::BadFrame);
        }
        match (&self.game_name, self.kind) {
            (Some(name), Kind::Data) => {
                let extension = check_data_path(&self.path).map_err(|_| Error::BadFrame)?;
                if self.replace || check_as(name).ok().as_ref() != Some(name) {
                    return Err(Error::BadFrame);
                }
                debug_assert!(extension.in_data_files());
            }
            (None, kind) if kind != Kind::Data => {
                let extension = check_stream_path(&self.path).map_err(|_| Error::BadFrame)?;
                if extension.kind != kind {
                    return Err(Error::BadFrame);
                }
            }
            _ => return Err(Error::BadFrame),
        }
        Ok(())
    }
}

impl AssetIndex {
    /// The bytes sent to games: compact JSON, so one index always gives the same bytes and the
    /// same hash.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        self.check()?;
        let bytes = serde_json::to_vec(self).map_err(|_| Error::BadFrame)?;
        if bytes.len() > MAX_ASSET_INDEX {
            return Err(Error::BadFrame);
        }
        Ok(bytes)
    }

    /// Read an index a server sent, refusing anything out of bounds.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > MAX_ASSET_INDEX {
            return Err(Error::BadFrame);
        }
        let index: Self = serde_json::from_slice(bytes).map_err(|_| Error::BadFrame)?;
        index.check()?;
        Ok(index)
    }

    /// Every bound: names, paths, sizes, counts, and no game name claimed twice with different
    /// content.
    pub fn check(&self) -> Result<(), Error> {
        let mut resources = BTreeSet::new();
        let mut claimed: std::collections::BTreeMap<String, &str> = Default::default();
        let (mut count, mut total) = (0usize, 0u64);
        for resource in &self.resources {
            check_name(&resource.name).map_err(|_| Error::BadFrame)?;
            if !resources.insert(resource.name.as_str()) || resource.files.is_empty() {
                return Err(Error::BadFrame);
            }
            let mut paths = BTreeSet::new();
            let mut weight = 0u64;
            for file in &resource.files {
                file.check()?;
                if !paths.insert(file.path.to_ascii_lowercase()) {
                    return Err(Error::BadFrame);
                }
                if let Some(hash) = claimed.insert(file.game_key(), &file.hash)
                    && hash != file.hash
                {
                    return Err(Error::BadFrame);
                }
                weight = weight.checked_add(file.size).ok_or(Error::BadFrame)?;
            }
            count += resource.files.len();
            total = total.checked_add(weight).ok_or(Error::BadFrame)?;
            if weight > MAX_ASSET_RESOURCE {
                return Err(Error::BadFrame);
            }
        }
        if count > MAX_ASSET_FILES || total > MAX_ASSET_TOTAL {
            return Err(Error::BadFrame);
        }
        Ok(())
    }

    /// Every file, with its resource's name.
    pub fn files(&self) -> impl Iterator<Item = (&str, &AssetFile)> {
        self.resources.iter().flat_map(|resource| {
            resource
                .files
                .iter()
                .map(move |file| (resource.name.as_str(), file))
        })
    }

    /// Every byte the index names, each distinct hash once.
    pub fn size(&self) -> u64 {
        let mut seen = BTreeSet::new();
        self.files()
            .filter(|(_, file)| seen.insert(file.hash.as_str()))
            .map(|(_, file)| file.size)
            .sum()
    }
}
