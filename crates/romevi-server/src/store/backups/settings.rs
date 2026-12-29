// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `[backups]` in server.toml: how often a copy is made, how many are kept, and where.

use crate::config::{Setting, Takes, Value, place};
use std::path::{Path, PathBuf};

const TABLE: &str = "backups";
/// The names the settings have as variables; the first two are read again while the server runs.
pub(crate) const EVERY_HOURS: &str = "backup_every_hours";
pub(crate) const KEEP: &str = "backup_keep";
const FOLDER: &str = "backup_folder";
/// The longest time between two backups: 30 days.
const MAX_HOURS: u64 = 720;
pub(crate) const DEFAULT_HOURS: u64 = 24;
const MAX_KEEP: u64 = 1000;
pub(crate) const DEFAULT_KEEP: u64 = 7;
const DEFAULT_FOLDER: &str = "backups";

pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        EVERY_HOURS,
        place(TABLE, "every_hours"),
        Takes::Whole(0, MAX_HOURS, " hours"),
        Value::Whole(DEFAULT_HOURS),
        module_path!(),
    ),
    Setting::live(
        KEEP,
        place(TABLE, "keep"),
        Takes::Whole(1, MAX_KEEP, " backups"),
        Value::Whole(DEFAULT_KEEP),
        module_path!(),
    ),
    Setting::start(
        FOLDER,
        place(TABLE, "folder"),
        Takes::Text,
        Value::Text(DEFAULT_FOLDER),
        module_path!(),
    ),
];

/// The folder the backups are in, seen from the server's own `folder`.
pub fn folder(variables: &[(String, String)], folder: &Path) -> PathBuf {
    let named = variables.iter().find(|(name, _)| name == FOLDER);
    let named = named.map(|(_, value)| value.trim());
    folder.join(
        named
            .filter(|value| !value.is_empty())
            .unwrap_or(DEFAULT_FOLDER),
    )
}

/// How many backups are kept, as the variables given at the start say.
pub fn keep(variables: &[(String, String)]) -> usize {
    let named = variables.iter().find(|(name, _)| name == KEEP);
    let named = named.and_then(|(_, value)| value.trim().parse().ok());
    named.unwrap_or(DEFAULT_KEEP as usize)
}
