// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The mods' files on the server's disk, in `mods/` of its folder: each package under its hash,
//! and beside it the game's files taken out of it.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, bail};
use romevi_mods::judge::Entry;
use romevi_mods::sha256;

/// The server's folder for mods.
const FOLDER: &str = "mods";
const PACKAGES: &str = "packages";
const FILES: &str = "files";
const PACKAGE_END: &str = "mod";

/// One of the game's files of a mod, as the server hands it out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GameFile {
    /// Its name alone, as the game will know it.
    pub leaf: String,
    pub blake3: String,
    pub size: u64,
    pub disk: PathBuf,
    pub modified: SystemTime,
}

/// The folder.
#[derive(Clone, Debug)]
pub(crate) struct Store {
    folder: PathBuf,
}

/// Write `bytes` to `path` so that nobody ever finds half of them there.
pub(crate) fn write_whole(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let folder = path.parent().context("a path without a folder")?;
    std::fs::create_dir_all(folder).with_context(|| format!("making {}", folder.display()))?;
    let part = path.with_extension("part");
    let write = || -> std::io::Result<()> {
        let mut file = std::fs::File::create(&part)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&part, path)
    };
    write().with_context(|| format!("writing {}", path.display()))
}

impl Store {
    pub(crate) fn of(server: &Path) -> Self {
        Self {
            folder: server.join(FOLDER),
        }
    }

    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    /// Where the package with `sha256` lies.
    pub(crate) fn package_path(&self, sha256: &str) -> PathBuf {
        let name = format!("{sha256}.{PACKAGE_END}");
        self.folder.join(PACKAGES).join(name)
    }

    /// The package with `sha256`, if it is there whole.
    pub(crate) fn package(&self, hash: &str) -> Option<Vec<u8>> {
        let bytes = std::fs::read(self.package_path(hash)).ok()?;
        (sha256(&bytes) == hash).then_some(bytes)
    }

    /// Keep a package.
    pub(crate) fn keep(&self, hash: &str, bytes: &[u8]) -> anyhow::Result<()> {
        if self.package(hash).is_some() {
            return Ok(());
        }
        write_whole(&self.package_path(hash), bytes)
    }

    /// The game's files of the package `hash`, written where they are not there already. Two
    /// files of one name in one mod cannot both be the game's.
    pub(crate) fn files(&self, hash: &str, entries: &[Entry]) -> anyhow::Result<Vec<GameFile>> {
        let folder = self.folder.join(FILES).join(hash);
        let mut files: Vec<GameFile> = Vec::with_capacity(entries.len());
        for entry in entries {
            let leaf = entry.path.rsplit('/').next().unwrap_or(&entry.path);
            let blake3 = romevi_session::resource::hash(&entry.bytes);
            let twin = files.iter().find(|one| one.leaf.eq_ignore_ascii_case(leaf));
            if let Some(twin) = twin {
                if twin.blake3 != blake3 {
                    bail!(
                        "it holds {leaf} twice with different contents: choices of its creator that ROME VI cannot make"
                    );
                }
                continue;
            }
            let disk = folder.join(&blake3);
            let there = std::fs::read(&disk).is_ok_and(|bytes| bytes == entry.bytes);
            if !there {
                write_whole(&disk, &entry.bytes)?;
            }
            files.push(GameFile {
                leaf: leaf.to_owned(),
                blake3,
                size: entry.bytes.len() as u64,
                modified: std::fs::metadata(&disk)?.modified()?,
                disk,
            });
        }
        Ok(files)
    }

    /// Delete packages and files of mods that no longer count: all but those with a hash in
    /// `keep`. What cannot be deleted stays.
    pub(crate) fn tidy(&self, keep: &[String]) {
        for part in [PACKAGES, FILES] {
            let Ok(entries) = std::fs::read_dir(self.folder.join(part)) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let hash = path.file_stem().and_then(|stem| stem.to_str());
                // Only what this store wrote is ever deleted.
                let ours = hash.filter(|hash| romevi_mods::is_sha256(hash));
                if ours.is_none_or(|hash| keep.iter().any(|kept| kept == hash)) {
                    continue;
                }
                let _ = if part == FILES {
                    std::fs::remove_dir_all(&path)
                } else {
                    std::fs::remove_file(&path)
                };
            }
        }
    }
}
