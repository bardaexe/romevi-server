// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A page's index: the page shown, its files with their sizes and hashes, and the sites it
//! may reach, as JSON.

use super::{MAX_BUNDLE, MAX_FILE, MAX_FILES, MAX_INDEX, MAX_SITES, check_path, check_site};
use crate::Error;
use crate::resource::{hash, validate_hash};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One file of a page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiFile {
    pub path: String,
    pub size: usize,
    pub hash: String,
}

/// A resource's page and the files it may load.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiIndex {
    /// The page shown, one of `files`.
    pub page: String,
    pub files: Vec<UiFile>,
    /// The sites on the web the page may reach (`ui_sites` in the manifest), each
    /// `https://host`, `https://host:port` or `https://*.host` ([`check_site`]). None: the page
    /// reaches nothing beyond its own files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sites: Vec<String>,
}

/// The index as the server names it in `UI`: how long it is and its hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiEntry {
    pub size: usize,
    pub hash: String,
}

impl UiIndex {
    /// The index of `files` (path → bytes) shown through `page`.
    pub fn build(page: &str, files: &BTreeMap<String, Vec<u8>>) -> Result<Self, Error> {
        let index = Self {
            page: page.to_owned(),
            files: files
                .iter()
                .map(|(path, bytes)| UiFile {
                    path: path.clone(),
                    size: bytes.len(),
                    hash: hash(bytes),
                })
                .collect(),
            sites: Vec::new(),
        };
        index.check()?;
        Ok(index)
    }

    /// The bytes sent to players; their hash names this version of the page.
    /// The bytes are the index's compact JSON, so the same index always gives the same bytes.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let bytes = serde_json::to_vec(self).map_err(|_| Error::BadFrame)?;
        if bytes.len() > MAX_INDEX {
            return Err(Error::BadFrame);
        }
        Ok(bytes)
    }

    /// Read an index a server sent, refusing anything out of bounds.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > MAX_INDEX {
            return Err(Error::BadFrame);
        }
        let index: Self = serde_json::from_slice(bytes).map_err(|_| Error::BadFrame)?;
        index.check()?;
        Ok(index)
    }

    fn check(&self) -> Result<(), Error> {
        if self.files.is_empty() || self.files.len() > MAX_FILES {
            return Err(Error::BadFrame);
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut total = 0usize;
        for file in &self.files {
            check_path(&file.path).map_err(|_| Error::BadFrame)?;
            validate_hash(&file.hash)?;
            total = total.checked_add(file.size).ok_or(Error::BadFrame)?;
            if file.size > MAX_FILE || !seen.insert(file.path.to_ascii_lowercase()) {
                return Err(Error::BadFrame);
            }
        }
        if total > MAX_BUNDLE || self.file(&self.page).is_none() {
            return Err(Error::BadFrame);
        }
        if self.sites.len() > MAX_SITES
            || self
                .sites
                .iter()
                .any(|site| check_site(site).as_deref() != Ok(site.as_str()))
        {
            return Err(Error::BadFrame);
        }
        Ok(())
    }

    /// The file a page asks for by path. Web servers on Windows ignore case, and many pages
    /// are written against one, so an exact match is preferred and a case-blind one accepted.
    pub fn file(&self, path: &str) -> Option<&UiFile> {
        self.files
            .iter()
            .find(|file| file.path == path)
            .or_else(|| {
                self.files
                    .iter()
                    .find(|file| file.path.eq_ignore_ascii_case(path))
            })
    }

    /// Every byte of the page.
    pub fn size(&self) -> usize {
        self.files.iter().map(|file| file.size).sum()
    }
}
