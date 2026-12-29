// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The way back: what a file held before the portal's page changed it, in `panel/history` of the
//! server's folder, the last [`KEPT`] of each. Secrets are never kept there.
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Serialize;

use super::order::Refusal;
use crate::config::private;

/// Where the panel keeps its own files, in the server's folder.
pub(crate) const PANEL: &str = "panel";
/// How many texts of a file are kept.
const KEPT: usize = 20;
/// What stands for `/` in the name of a file's folder here; no path has it twice in a row.
const SEPARATOR: &str = "+";

/// One text kept.
#[derive(Debug, Serialize)]
pub(crate) struct Kept {
    /// Unix milliseconds at which it was replaced: its name.
    pub(crate) at: u64,
    pub(crate) bytes: u64,
}

fn folder(root: &Path, path: &str) -> PathBuf {
    let name = path.replace(SEPARATOR, "++").replace('/', SEPARATOR);
    root.join(PANEL).join("history").join(name)
}

/// Keeps `text`, which the file `path` held until now.
pub(crate) fn keep(root: &Path, path: &str, text: &str) -> Result<(), Refusal> {
    let folder = folder(root, path);
    private::folder(&root.join(PANEL))?;
    private::folder(&folder)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0));
    private::write(&folder.join(now.to_string()), text.as_bytes())?;
    for old in list(root, path).into_iter().skip(KEPT) {
        let _ = fs::remove_file(folder.join(old.at.to_string()));
    }
    Ok(())
}

/// What is kept of the file `path`, newest first.
pub(crate) fn list(root: &Path, path: &str) -> Vec<Kept> {
    let Ok(entries) = fs::read_dir(folder(root, path)) else {
        return Vec::new();
    };
    let mut kept: Vec<Kept> = entries
        .flatten()
        .filter_map(|entry| {
            Some(Kept {
                at: entry.file_name().to_str()?.parse().ok()?,
                bytes: entry.metadata().ok()?.len(),
            })
        })
        .collect();
    kept.sort_by_key(|one| std::cmp::Reverse(one.at));
    kept
}

/// The text of the file `path` kept `at` that time.
pub(crate) fn read(root: &Path, path: &str, at: u64) -> Result<String, Refusal> {
    fs::read_to_string(folder(root, path).join(at.to_string()))
        .map_err(|_| Refusal::missing("that version is not kept any more"))
}
