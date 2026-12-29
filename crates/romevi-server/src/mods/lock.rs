// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `mods.lock.json`: which version and which exact file each mod is, and those one step away. The
//! server writes it and nobody else; the owner's words are in `mods.toml`.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, bail};
use romevi_mods::listing::ViceMods;
use serde::{Deserialize, Serialize};

use super::places::Found;
use super::settings::Wanted;
use super::source::renamed;

pub(crate) const FILE: &str = "mods.lock.json";
const FORMAT: u32 = 1;

/// One mod's exact file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Pinned {
    /// As `mods.toml` named it: another source is another mod.
    pub source: String,
    /// The `file` of `mods.toml` it was picked by.
    #[serde(default)]
    pub picked: Option<String>,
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
    pub(crate) fn of(wanted: &Wanted, found: Found, sha256: String) -> Self {
        Self {
            source: wanted.source.to_string(),
            picked: wanted.file.clone(),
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

/// A mod's file now, the one before it, and the newest one that passed every check: when the
/// owner writes one of those versions, its file is here already.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Kept {
    pub now: Pinned,
    #[serde(default)]
    pub before: Option<Pinned>,
    #[serde(default)]
    pub newest: Option<Pinned>,
}

impl Kept {
    /// Every file it names.
    pub(crate) fn all(&self) -> impl Iterator<Item = &Pinned> {
        [Some(&self.now), self.before.as_ref(), self.newest.as_ref()]
            .into_iter()
            .flatten()
    }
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
        let mut lock: Self = serde_json::from_slice(&text)
            .with_context(|| format!("{FILE} is broken: put a good copy back, or delete it (mods without a version in mods.toml then take their newest one)"))?;
        if lock.format != FORMAT {
            bail!("{FILE} is of another version of the server");
        }
        for kept in lock.mods.values_mut() {
            let all = [
                Some(&mut kept.now),
                kept.before.as_mut(),
                kept.newest.as_mut(),
            ];
            for pinned in all.into_iter().flatten() {
                if let Some(source) = renamed(&pinned.source) {
                    pinned.source = source;
                }
            }
        }
        Ok(lock)
    }

    pub(crate) fn write(&self, folder: &Path) -> anyhow::Result<()> {
        let text = serde_json::to_vec_pretty(self)?;
        super::store::write_whole(&folder.join(FILE), &text)
    }

    /// Mod `id` is `pinned` from now on; what it was stays as the one before.
    pub(crate) fn set(&mut self, id: &str, pinned: Pinned) {
        let kept = match self.mods.remove(id) {
            Some(kept) if kept.now.sha256 == pinned.sha256 => Kept {
                now: pinned,
                ..kept
            },
            Some(kept) => Kept {
                before: Some(kept.now).filter(|before| before.source == pinned.source),
                newest: kept.newest.filter(|newest| newest.source == pinned.source),
                now: pinned,
            },
            None => Kept {
                now: pinned,
                before: None,
                newest: None,
            },
        };
        self.mods.insert(id.to_owned(), kept);
    }
}
