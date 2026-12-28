// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a manifest's run has read so far, shared with the functions it calls.

use super::*;
use mlua::{Lua, Value};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

#[derive(Default)]
pub(super) struct Reading {
    pub(super) lists: BTreeMap<&'static str, Vec<String>>,
    /// `description`, `author` and `version`.
    pub(super) texts: BTreeMap<&'static str, String>,
    /// `compatible_mode`, when the manifest set it.
    pub(super) compatible: Option<bool>,
    pub(super) notes: Vec<String>,
    /// The first entry that cannot be used: the manifest stops there.
    pub(super) failure: Option<ManifestError>,
    /// `ui_page`, and the line it is on.
    pub(super) page: Option<(String, Option<usize>)>,
    /// Every `files` entry as written, for the page.
    pub(super) ui_files: Vec<String>,
    /// `dui_pages`, checked, each once.
    pub(super) dui_pages: Vec<String>,
    /// `gfx_movies`, checked, each once.
    pub(super) gfx_movies: Vec<String>,
    /// `ui_sites`, checked.
    pub(super) sites: Vec<String>,
    /// `permissions`: each name once, with its reason.
    pub(super) permissions: Vec<(String, String)>,
    /// The first `files` entry only a page may have (a pattern, an image...): refused at
    /// the end unless the manifest has `ui_page` or `dui_pages`.
    pub(super) page_only: Option<ManifestError>,
    /// `data_files`: each file and the game's name it stands in for.
    pub(super) data_files: Vec<DataFile>,
}

/// The manifest line that called into Rust (level 1: the caller of this function).
pub(super) fn line(lua: &mlua::Lua) -> Option<usize> {
    lua.inspect_stack(1, |debug| debug.current_line()).flatten()
}

/// The reading the key functions of one manifest share.
pub(super) type Shared = Arc<Mutex<Reading>>;

pub(super) fn locked(reading: &Shared) -> mlua::Result<std::sync::MutexGuard<'_, Reading>> {
    reading
        .lock()
        .map_err(|error| mlua::Error::runtime(error.to_string()))
}

/// Record `message` at `line` as why the manifest cannot be used (the first such stays), and
/// give the error that stops the chunk there.
pub(super) fn refuse(reading: &Shared, line: Option<usize>, message: String) -> mlua::Error {
    let error = ManifestError::new(line, message);
    let raised = mlua::Error::runtime(error.to_string());
    if let Ok(mut reading) = reading.lock() {
        reading.failure.get_or_insert(error);
    }
    raised
}

/// The entries of a table's sequence: 1, 2, ... up to the first nil.
pub(super) fn sequence(table: &mlua::Table) -> mlua::Result<Vec<Value>> {
    let mut entries = Vec::new();
    for index in 1.. {
        let entry: Value = table.raw_get(index)?;
        if entry.is_nil() {
            break;
        }
        entries.push(entry);
    }
    Ok(entries)
}

/// One key function of the manifest: `check` turns its argument into a change of the reading,
/// or the words of a refusal.
pub(super) fn key(
    lua: &Lua,
    reading: &Shared,
    name: &'static str,
    check: impl Fn(&mut Reading, Option<usize>, &Value) -> mlua::Result<Result<(), String>>
    + Send
    + 'static,
) -> mlua::Result<()> {
    let shared = Arc::clone(reading);
    let function = lua.create_function(move |lua, value: Value| {
        let at = line(lua);
        let outcome = check(&mut *locked(&shared)?, at, &value)?;
        outcome.map_err(|message| refuse(&shared, at, message))
    })?;
    lua.globals().set(name, function)
}

/// A list key's entries: one name, or a table of names.
pub(super) fn names(
    plural: &str,
    singular: &str,
    value: &Value,
) -> mlua::Result<Result<Vec<String>, String>> {
    let entries = match value {
        Value::String(text) => return Ok(Ok(vec![text.to_string_lossy()])),
        Value::Table(table) => sequence(table)?,
        other => {
            let example = match plural {
                "dependencies" => "other",
                "needs_mods" => "benches",
                "dui_pages" => "ui/screen.html",
                "gfx_movies" => "hud/speed.gfx",
                _ => "file.lua",
            };
            return Ok(Err(format!(
                "`{singular}` takes a quoted name ('{example}') or a list ({{ 'a', 'b' }}), not {}",
                kind(other)
            )));
        }
    };
    if entries.len() > ENTRIES {
        return Ok(Err(format!(
            "`{plural}` lists {} entries at once; at most {ENTRIES}",
            entries.len()
        )));
    }
    let mut names = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        match entry {
            Value::String(text) => names.push(text.to_string_lossy()),
            other => {
                return Ok(Err(format!(
                    "`{plural}` entry {} is {}, not a quoted name",
                    index + 1,
                    kind(other)
                )));
            }
        }
    }
    Ok(Ok(names))
}
