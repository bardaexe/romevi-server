// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `mods.lock.json`: which version and which exact file each mod is now, and which it was before.
//! The server writes it; the owner's words are in `mods.toml`.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, bail};
use romevi_mods::listing::ViceMods;
use serde::{Deserialize, Serialize};

use super::places::Found;

pub(crate) const FILE: &str = "mods.lock.json";
const FORMAT: u32 = 1;

/// One mod's exact file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Pinned {
    /// As `mods.toml` named it: another source is another mod.
    pub source: String,
    pub version: String,
    pub sha256: String,
    pub blake3: String,
    pub size: u64,
    pub file: String,
    pub url: String,
    pub name: String,
    pub creator: String,
    pub license: String,
    pub page: String,
    pub vicemods: Option<ViceMods>,
    /// The server has the file itself. Without it nobody looked inside: it counts as a program.
    pub seen: bool,
    pub program: bool,
}

impl Pinned {
    /// `found` with what the server knows of its bytes.
    pub(crate) fn of(source: String, found: Found, sha256: String) -> Self {
        Self {
            source,
            version: found.version,
            sha256,
            blake3: found.blake3.unwrap_or_default(),
            size: found.size.unwrap_or_default(),
            file: found.file,
            url: found.url,
            name: found.name,
            creator: found.creator,
            license: found.license,
            page: found.page,
            vicemods: found.vicemods,
            seen: false,
            program: true,
        }
    }
}

/// A mod's file now, and the one before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Kept {
    pub now: Pinned,
    #[serde(default)]
    pub before: Option<Pinned>,
}

/// The whole file, by the mods' ids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Lock {
    format: u32,
    pub mods: BTreeMap<String, Kept>,
}

impl Default for Lock {
    fn default() -> Self {
        Self {
            format: FORMAT,
            mods: BTreeMap::new(),
        }
    }
}

impl Lock {
    /// The file in `folder`; empty without one. A broken one is an error: starting over would
    /// quietly take other versions.
    pub(crate) fn read(folder: &Path) -> anyhow::Result<Self> {
        let text = match std::fs::read(folder.join(FILE)) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            other => other.with_context(|| format!("reading {FILE}"))?,
        };
        let lock: Self = serde_json::from_slice(&text)
            .with_context(|| format!("{FILE} is broken: put a good copy back, or delete it"))?;
        if lock.format != FORMAT {
            bail!("{FILE} is of another version of the server");
        }
        Ok(lock)
    }

    pub(crate) fn write(&self, folder: &Path) -> anyhow::Result<()> {
        let text = serde_json::to_vec_pretty(self)?;
        super::store::write_whole(&folder.join(FILE), &text)
    }

    /// Mod `id` is `pinned` from now on; what it was stays as the one before.
    pub(crate) fn set(&mut self, id: &str, pinned: Pinned) {
        let before = self.mods.remove(id);
        let before = match before {
            Some(kept) if kept.now.sha256 == pinned.sha256 => kept.before,
            Some(kept) => Some(kept.now),
            None => None,
        };
        let now = Kept {
            now: pinned,
            before,
        };
        self.mods.insert(id.to_owned(), now);
    }

    /// Mod `id` is what it was before, and the other way round.
    pub(crate) fn swap(&mut self, id: &str) -> anyhow::Result<&Pinned> {
        let kept = self
            .mods
            .get_mut(id)
            .with_context(|| format!("there is no mod {id}"))?;
        let before = kept.before.take();
        let before = before.with_context(|| format!("{id} had no other version before"))?;
        kept.before = Some(std::mem::replace(&mut kept.now, before));
        Ok(&kept.now)
    }
}
