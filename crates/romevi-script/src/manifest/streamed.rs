// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The keys about streamed assets and maps: `replace`, `data_files` and `maps`. The files they
//! name are checked again when the resource starts, against what is on disk.

use super::*;
use mlua::{Lua, Value};
use romevi_session::assets::limits::{MAX_DATA_FILES, MAX_REPLACE};

/// Why a manifest lists too many `replace` entries.
pub(super) fn too_many_replaced(count: usize) -> Option<String> {
    (count > MAX_REPLACE).then(|| format!("`replace` lists {count} files; at most {MAX_REPLACE}"))
}
use romevi_session::assets::name::{check_as, check_data_path, check_leaf};
use romevi_session::resource::check_path;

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

/// A `maps` entry: a script of the resource (`.pluto` or `.lua`) that returns its placements.
pub(super) fn check_map(value: &str) -> Result<(), String> {
    check_path(value).map_err(|why| format!("in `maps`, {why}"))?;
    if !super::SCRIPT_EXTENSIONS
        .iter()
        .any(|extension| value.ends_with(extension))
    {
        return Err(format!(
            "in `maps`, `{value}` is not a .pluto or .lua file; a map file returns a list of placements"
        ));
    }
    Ok(())
}

/// `data_files` and `data_file`: `{ file = 'data/x.zmt', as = 'zion2/handlinginfo' }`, one or a
/// list of them.
pub(super) fn install_data_files(lua: &Lua, reading: &Shared) -> mlua::Result<()> {
    for name in ["data_files", "data_file"] {
        key(lua, reading, name, move |reading, _, value| {
            let Value::Table(table) = value else {
                return Ok(Err(format!(
                    "`{name}` takes {{ file = 'data/x.zmt', as = 'name' }} or a list of them, \
                     not {}",
                    kind(value)
                )));
            };
            let entries = if table.raw_get::<Value>("file")?.is_nil() {
                sequence(table)?
            } else {
                vec![value.clone()]
            };
            for (index, entry) in entries.iter().enumerate() {
                let data_file = match entry_of(name, index, entry)? {
                    Ok(data_file) => data_file,
                    Err(why) => return Ok(Err(why)),
                };
                if reading.data_files.len() >= MAX_DATA_FILES {
                    return Ok(Err(format!(
                        "a resource lists at most {MAX_DATA_FILES} data files"
                    )));
                }
                if let Some(twice) = reading
                    .data_files
                    .iter()
                    .find(|known| known.game_name == data_file.game_name)
                {
                    return Ok(Err(format!(
                        "in `{name}`, `{}` and `{}` both stand in for `{}`",
                        twice.file, data_file.file, data_file.game_name
                    )));
                }
                reading.data_files.push(data_file);
            }
            Ok(Ok(()))
        })?;
    }
    Ok(())
}

/// One `data_files` entry, checked.
fn entry_of(name: &str, index: usize, entry: &Value) -> mlua::Result<Result<DataFile, String>> {
    let Value::Table(table) = entry else {
        return Ok(Err(format!(
            "`{name}` entry {} is {}, not {{ file = ..., as = ... }}",
            index + 1,
            kind(entry)
        )));
    };
    let text = |field: &str| -> mlua::Result<Option<String>> {
        Ok(match table.raw_get::<Value>(field)? {
            Value::String(text) => Some(text.to_string_lossy()),
            _ => None,
        })
    };
    let (Some(file), Some(game_name)) = (text("file")?, text("as")?) else {
        return Ok(Err(format!(
            "`{name}` entry {} needs `file` and `as`, both quoted",
            index + 1
        )));
    };
    if let Err(why) = check_data_path(&file) {
        return Ok(Err(format!("in `{name}`, {why}")));
    }
    match check_as(&game_name) {
        Ok(game_name) => Ok(Ok(DataFile { file, game_name })),
        Err(why) => Ok(Err(format!("in `{name}`, {why}"))),
    }
}
