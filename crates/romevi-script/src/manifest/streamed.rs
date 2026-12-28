// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The keys about streamed assets and maps: `replace`, `data_files` and `maps`. The files they
//! name are checked again when the resource starts, against what is on disk.

use super::{DataFile, SCRIPT_EXTENSION};
use romevi_session::assets::limits::MAX_REPLACE;
use romevi_session::assets::name::{check_as, check_data_path, check_leaf};
use romevi_session::resource::check_path;

/// Why a manifest lists too many `replace` entries.
pub(super) fn too_many_replaced(count: usize) -> Option<String> {
    (count > MAX_REPLACE).then(|| format!("`replace` lists {count} files; at most {MAX_REPLACE}"))
}

/// A `replace` entry: the name of a file in `stream/` (`garage_sign.ztd`).
pub(super) fn check_replace(value: &str) -> Result<(), String> {
    let extension = check_leaf(value).map_err(|why| format!("in `replace`, {why}"))?;
    if !extension.in_stream() {
        return Err(format!(
            "in `replace`, `{value}` is not a file `stream/` holds; data files stand in for the \
             game's own through `data_files`"
        ));
    }
    Ok(())
}

/// A `maps` entry: a script of the resource (`.lua`) that returns its placements.
pub(super) fn check_map(value: &str) -> Result<(), String> {
    check_path(value).map_err(|why| format!("in `maps`, {why}"))?;
    if !value.ends_with(SCRIPT_EXTENSION) {
        return Err(format!(
            "in `maps`, `{value}` is not a .lua file; a map file returns a list of placements"
        ));
    }
    Ok(())
}

impl DataFile {
    /// A `data_files` entry: the resource's `file`, standing in for what the game calls
    /// `stands_in`.
    pub(super) fn checked(file: String, stands_in: &str) -> Result<Self, String> {
        let wrong = |why: String| format!("in `data_files`, {why}");
        check_data_path(&file).map_err(|why| wrong(why.to_string()))?;
        let game_name = check_as(stands_in).map_err(|why| wrong(why.to_string()))?;
        Ok(Self { file, game_name })
    }
}
