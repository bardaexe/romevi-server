// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The files `romevi-server init` writes, and who may read the one with the secrets.
use super::{CONFIG_FILE, MODS_FILE, PERMISSIONS_FILE, SECRETS_FILE, Settings};
use anyhow::Context;
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

/// The starter files `romevi-server init` writes, built into the program.
const STARTERS: [(&str, &str); 4] = [
    (CONFIG_FILE, include_str!("../../../../server.example.toml")),
    (
        PERMISSIONS_FILE,
        include_str!("../../../../permissions.example.toml"),
    ),
    (
        SECRETS_FILE,
        include_str!("../../../../secrets.example.toml"),
    ),
    (MODS_FILE, include_str!("../../../../mods.example.toml")),
];
/// The resource that puts players into the world: the starter server.toml and every built-in
/// template start it.
pub(crate) const SPAWN_RESOURCE: [(&str, &str); 2] = [
    (
        "resources/spawnmanager/manifest.toml",
        include_str!("../../../../templates/resources/spawnmanager/manifest.toml"),
    ),
    (
        "resources/spawnmanager/server.lua",
        include_str!("../../../../templates/resources/spawnmanager/server.lua"),
    ),
];
/// Who may read secrets.toml where files have such permissions: its owner alone.
#[cfg(unix)]
const OWNER_ONLY: u32 = 0o600;
/// The permissions of the group and of everyone else.
#[cfg(unix)]
const OTHERS: u32 = 0o077;

/// Writes [`SPAWN_RESOURCE`] into `directory`; nothing when its folder is there already: what an
/// owner changed or took out of it stays so. Returns the files written.
fn spawn_resource(directory: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let files = SPAWN_RESOURCE.map(|(path, text)| (directory.join(path), text));
    let folder = files[0].0.parent().unwrap_or(directory);
    if folder.exists() {
        return Ok(Vec::new());
    }
    fs::create_dir_all(folder).with_context(|| format!("making {}", folder.display()))?;
    for (path, text) in &files {
        fs::write(path, text).with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(files.map(|(path, _)| path).into())
}

impl Settings {
    /// First run: writes server.toml, permissions.toml, secrets.toml and mods.toml into
    /// `directory` (made if missing), each only if no file of that name is there, and
    /// [`SPAWN_RESOURCE`], if no folder of its name is there. Returns the files written.
    pub fn initialize(directory: &Path) -> anyhow::Result<Vec<PathBuf>> {
        fs::create_dir_all(directory).with_context(|| format!("making {}", directory.display()))?;
        let mut written = Vec::new();
        for (name, text) in STARTERS {
            let path = directory.join(name);
            // create_new checks and creates in one step: an owner's file is never replaced.
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            if name == SECRETS_FILE {
                std::os::unix::fs::OpenOptionsExt::mode(&mut options, OWNER_ONLY);
            }
            match options.open(&path) {
                Ok(mut file) => {
                    file.write_all(text.as_bytes())
                        .with_context(|| format!("writing {}", path.display()))?;
                    written.push(path);
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(error).with_context(|| format!("writing {}", path.display()));
                }
            }
        }
        written.extend(spawn_resource(directory)?);
        Ok(written)
    }

    /// A warning when others on this machine can read secrets.toml.
    pub fn open_secrets(&self) -> Option<String> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(self.config_directory.join(SECRETS_FILE))
                .ok()?
                .permissions()
                .mode();
            (mode & OTHERS != 0).then(|| {
                format!(
                    "others on this machine can read {SECRETS_FILE}: run `chmod 600 {SECRETS_FILE}`"
                )
            })
        }
        #[cfg(not(unix))]
        None
    }
}
