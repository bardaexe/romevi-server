// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The portal's list of blocked mods: read, its signature checked, and kept on disk, so that what
//! it blocks stays blocked while the portal cannot be reached.

use std::path::PathBuf;

use anyhow::{Context, bail};
use romevi_mods::blocked::Blocked;

use super::store::write_whole;
use super::web::Web;
use crate::update::signature::{RELEASE_KEYS, signed};

const PATH: &str = "/api/v1/mods/blocked";
const TYPE: &str = "romevi-mod-blocklist+jws";
const FILE: &str = "blocked.jws";
const MAX_LIST: u64 = 1 << 20;

/// The list this server goes by.
pub(crate) struct Keeper {
    kept: PathBuf,
    address: String,
    keys: Vec<String>,
    list: Option<Blocked>,
}

impl Keeper {
    /// The list kept in `folder`, read at `now`, and the portal at `portal` for newer ones.
    pub(crate) fn new(folder: &std::path::Path, portal: &str, now: u64) -> Self {
        let keys = RELEASE_KEYS.iter().map(|key| (*key).to_owned()).collect();
        Self::with_keys(folder, portal, now, keys)
    }

    pub(crate) fn with_keys(
        folder: &std::path::Path,
        portal: &str,
        now: u64,
        keys: Vec<String>,
    ) -> Self {
        let kept = folder.join(FILE);
        let text = std::fs::read_to_string(&kept).ok();
        let list = text.and_then(|text| read(&text, &keys, now).ok());
        Self {
            address: format!("{}{PATH}", portal.trim_end_matches('/')),
            kept,
            keys,
            list,
        }
    }

    /// The list as last read; none when none was ever read.
    pub(crate) fn list(&self) -> Option<&Blocked> {
        self.list.as_ref()
    }

    #[cfg(test)]
    pub(super) fn put(&mut self, list: Blocked) {
        self.list = Some(list);
    }

    /// Ask the portal at `now`. Whatever goes wrong, the list there is stays.
    pub(crate) fn refresh(&mut self, web: &dyn Web, now: u64) -> anyhow::Result<()> {
        let bytes = web.read(&self.address, MAX_LIST)?;
        let text = String::from_utf8(bytes).context("the list of blocked mods is not text")?;
        let list = read(&text, &self.keys, now)?;
        if !list.replaces(self.list.as_ref()) {
            bail!("the portal's list of blocked mods is older than the one kept");
        }
        write_whole(&self.kept, text.as_bytes())?;
        self.list = Some(list);
        Ok(())
    }
}

fn read(text: &str, keys: &[String], now: u64) -> anyhow::Result<Blocked> {
    let payload = signed(text, TYPE, keys).context("the list of blocked mods")?;
    Blocked::read(&serde_json::to_vec(&payload)?, now).context("the list of blocked mods is broken")
}
