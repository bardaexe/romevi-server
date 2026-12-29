// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `mods.toml` checked without starting the server and without the internet: what it says, and the
//! files in the server's folder it names.

use std::path::Path;

use anyhow::anyhow;
use romevi_mods::judge::{MAX_UNPACKED, judge};

use super::desk::own_file;
use super::lock::Lock;
use super::set::is_program;
use super::settings::{self, FILE};

/// Whether a server takes `text` as its `mods.toml`.
pub fn check_text(text: &str) -> anyhow::Result<()> {
    settings::parse(text).map(drop)
}

/// What the owner should change in the `mods.toml` of `folder`, though a server takes it.
pub fn warnings(folder: &Path) -> Vec<String> {
    settings::read(folder).map_or_else(|_| Vec::new(), |mods| settings::warnings(&mods))
}

/// Checks `mods.toml` in `folder`, its lock file and the files `path` names: how many mods there
/// are. What lies elsewhere is looked at when the server starts.
pub fn check_folder(folder: &Path) -> anyhow::Result<usize> {
    let wanted = settings::read(folder)?;
    Lock::read(folder)?;
    for one in &wanted {
        let Some(path) = &one.path else { continue };
        let judged = own_file(folder, path)
            .and_then(|bytes| is_program(&judge(path, &bytes, MAX_UNPACKED).verdict));
        judged.map_err(|why| anyhow!("{FILE}:{}: [mod.{}]: {why:#}", one.line, one.id))?;
    }
    Ok(wanted.len())
}
