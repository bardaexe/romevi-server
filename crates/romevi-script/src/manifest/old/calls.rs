// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The functions a `manifest.lua` calls (`script`, `files`, `ui_page`, ...), installed in its
//! sandbox: each hands its argument to [`Reading`], whose rules are those of `manifest.toml`.

use super::super::keys::{self, KEYS, TAKES, Takes};
use super::super::reading::{Entry, Reading};
use super::super::{List, ManifestError};
use super::FILE;
use mlua::{Lua, Table, Value};
use std::sync::{Arc, Mutex, MutexGuard};

/// The most entries one call of a list key takes.
const ENTRIES: usize = 64;

/// The keys with a second name, for one entry (`script 'a.lua'`).
const SINGULARS: [(&str, &str); 9] = [
    ("script", "scripts"),
    ("file", "files"),
    ("dependency", "dependencies"),
    ("needs_mod", "needs_mods"),
    ("dui_page", "dui_pages"),
    ("gfx_movie", "gfx_movies"),
    ("ui_site", "ui_sites"),
    ("map", "maps"),
    ("data_file", "data_files"),
];

/// What the manifest's run has read so far.
#[derive(Default)]
pub(super) struct State {
    pub(super) reading: Reading,
    /// The first entry that cannot be used: the manifest stops there.
    pub(super) failure: Option<ManifestError>,
    /// Whether `compatible_mode` was set.
    mode_set: bool,
}

type Shared = Arc<Mutex<State>>;

/// Why no manifest was read.
pub(super) enum Refused {
    Manifest(ManifestError),
    Lua(mlua::Error),
}

impl From<mlua::Error> for Refused {
    fn from(error: mlua::Error) -> Self {
        Self::Lua(error)
    }
}

/// Why a call's argument is refused: what is wrong with the manifest, or Lua's own error.
type Read<T> = Result<T, Refused>;

pub(super) fn locked(shared: &Shared) -> mlua::Result<MutexGuard<'_, State>> {
    let state = shared.lock();
    state.map_err(|error| mlua::Error::runtime(error.to_string()))
}

/// The key functions, and an error for every other name the manifest reads.
pub(super) fn install(lua: &Lua, shared: &Shared) -> mlua::Result<()> {
    for (name, takes) in TAKES {
        key(lua, shared, (name, name), takes)?;
        for (singular, _) in SINGULARS.iter().filter(|(_, key)| *key == name) {
            key(lua, shared, (singular, name), takes)?;
        }
    }
    refuse_unknown(lua, shared)
}

/// The function `called`, which gives the key `name` its value.
fn key(
    lua: &Lua,
    shared: &Shared,
    (called, name): (&'static str, &'static str),
    takes: Takes,
) -> mlua::Result<()> {
    let shared = Arc::clone(shared);
    let function = lua.create_function(move |lua, value: Value| {
        let at = line(lua);
        let given = give(&mut *locked(&shared)?, (called, name), takes, &value, at);
        given.map_err(|refused| match refused {
            Refused::Manifest(error) => refuse(&shared, error),
            Refused::Lua(error) => error,
        })
    })?;
    lua.globals().set(called, function)
}

/// The manifest line that called into Rust (level 1: the caller of this function).
fn line(lua: &Lua) -> Option<usize> {
    lua.inspect_stack(1, |debug| debug.current_line()).flatten()
}

/// Records `error` as why the manifest cannot be used (the first such stays), and gives the
/// error that stops the run there.
fn refuse(shared: &Shared, error: ManifestError) -> mlua::Error {
    let raised = mlua::Error::runtime(error.to_string());
    if let Ok(mut state) = shared.lock() {
        state.failure.get_or_insert(error);
    }
    raised
}

/// Gives the key `name` its `value`, written at line `at` with the name `called`.
fn give(
    state: &mut State,
    (called, name): (&str, &str),
    takes: Takes,
    value: &Value,
    at: Option<usize>,
) -> Read<()> {
    let wrong = |why: String| Refused::Manifest(ManifestError::new(at, why));
    let reading = &mut state.reading;
    match takes {
        Takes::List(list) => {
            let names = names(list, value)?.map_err(wrong)?;
            let entries = names.into_iter().map(|name| Entry { name, line: at });
            let given = reading.list(list, entries.collect());
            given.map_err(Refused::Manifest)
        }
        Takes::Text => {
            let text = quoted(called, value).map_err(wrong)?;
            reading.text(name, text).map_err(wrong)
        }
        Takes::Page => {
            let page = quoted(called, value).map_err(wrong)?;
            if reading.manifest.ui_page.is_some() {
                let why = "`ui_page` is set twice; a resource has one page";
                return Err(wrong(why.to_owned()));
            }
            reading.page(page).map_err(wrong)
        }
        Takes::Switch => {
            let mode = quoted(called, value).map_err(wrong)?;
            if !["on", "off"].contains(&mode.as_str()) {
                let why = format!("`{called}` is 'on' or 'off', not '{mode}'");
                return Err(wrong(why));
            }
            if std::mem::replace(&mut state.mode_set, true) {
                return Err(wrong(format!("`{called}` is set twice")));
            }
            reading.manifest.compatible_mode = mode == "on";
            Ok(())
        }
        Takes::Permissions => {
            for (name, reason) in permissions(value)?.map_err(wrong)? {
                let given = reading.permission(&name, reason.as_deref());
                given.map_err(wrong)?;
            }
            Ok(())
        }
        Takes::DataFiles => {
            for (file, stands_in) in data_files(value)?.map_err(wrong)? {
                reading.data_file(file, &stands_in).map_err(wrong)?;
            }
            Ok(())
        }
    }
}

/// What a Lua value is, in a sentence.
fn kind(value: &Value) -> &'static str {
    match value {
        Value::Nil => "nothing (nil)",
        Value::Boolean(_) => "a boolean",
        Value::Integer(_) | Value::Number(_) => "a number",
        Value::Table(_) => "a table",
        Value::Function(_) => "a function",
        _ => "a value of another kind",
    }
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.to_string_lossy()),
        _ => None,
    }
}

/// The text a key that takes one is given.
fn quoted(called: &str, value: &Value) -> Result<String, String> {
    let found = kind(value);
    text(value).ok_or_else(|| format!("`{called}` takes quoted text ('...'), not {found}"))
}

/// The entries of a table's sequence: 1, 2, ... up to the first nil.
fn sequence(table: &Table) -> mlua::Result<Vec<Value>> {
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

/// A list key's entries: one name, or a table of names.
fn names(list: List, value: &Value) -> mlua::Result<Result<Vec<String>, String>> {
    let (key, sample) = (list.name(), list.sample());
    let entries = match value {
        Value::Table(table) => sequence(table)?,
        one => match text(one) {
            Some(name) => return Ok(Ok(vec![name])),
            None => {
                return Ok(Err(format!(
                    "`{key}` takes a quoted name ('{sample}') or a list ({{ 'a', 'b' }}), not {}",
                    kind(one)
                )));
            }
        },
    };
    if entries.len() > ENTRIES && list != List::UiSites {
        return Ok(Err(format!(
            "`{key}` lists {} entries at once; at most {ENTRIES}",
            entries.len()
        )));
    }
    let name = |(index, entry): (usize, &Value)| {
        let found = kind(entry);
        let place = index + 1;
        text(entry).ok_or_else(|| format!("`{key}` entry {place} is {found}, not a quoted name"))
    };
    Ok(entries.iter().enumerate().map(name).collect())
}

/// `permissions`' names, each with its reason when that is text.
type Reasons = Vec<(String, Option<String>)>;

/// `permissions { email = 'We send your receipts there' }`.
fn permissions(value: &Value) -> mlua::Result<Result<Reasons, String>> {
    let example = "{ email = 'We send your receipts there' }";
    let Value::Table(table) = value else {
        let found = kind(value);
        return Ok(Err(format!(
            "`permissions` takes a table ({example}), not {found}"
        )));
    };
    let mut given = Vec::new();
    for pair in table.pairs::<Value, Value>() {
        let (name, reason) = pair?;
        let Some(name) = text(&name) else {
            return Ok(Err(format!(
                "`permissions` gives each name its reason: {example}"
            )));
        };
        given.push((name, text(&reason)));
    }
    given.sort();
    Ok(Ok(given))
}

/// `data_files`: `{ file = 'data/x.zmt', as = 'zion2/handlinginfo' }`, one or a list of them.
fn data_files(value: &Value) -> mlua::Result<Result<Vec<(String, String)>, String>> {
    let Value::Table(table) = value else {
        let found = kind(value);
        return Ok(Err(format!(
            "`data_files` takes {{ file = 'data/x.zmt', as = 'name' }} or a list of them, not {found}"
        )));
    };
    let entries = match table.raw_get::<Value>("file")? {
        Value::Nil => sequence(table)?,
        _ => vec![value.clone()],
    };
    let mut files = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let place = index + 1;
        let Value::Table(entry) = entry else {
            let found = kind(entry);
            return Ok(Err(format!(
                "`data_files` entry {place} is {found}, not {{ file = ..., as = ... }}"
            )));
        };
        let field = |name: &str| Ok::<_, mlua::Error>(text(&entry.raw_get(name)?));
        let (Some(file), Some(stands_in)) = (field("file")?, field("as")?) else {
            return Ok(Err(format!(
                "`data_files` entry {place} needs `file` and `as`, both quoted"
            )));
        };
        files.push((file, stands_in));
    }
    Ok(Ok(files))
}

/// Every other name the manifest reads: an error that names it, and the closest key.
fn refuse_unknown(lua: &Lua, shared: &Shared) -> mlua::Result<()> {
    let mut names = KEYS.to_vec();
    names.extend(SINGULARS.map(|(singular, _)| singular));
    // Lua's own functions are globals already; any other name read is not a key.
    let shared = Arc::clone(shared);
    let unknown =
        lua.create_function(move |lua, (_, name): (Value, Value)| -> mlua::Result<()> {
            let message = match text(&name) {
                Some(key) => keys::unknown(&key, &names),
                None => format!("unknown key '{}'", kind(&name)),
            };
            Err(refuse(&shared, ManifestError::new(line(lua), message)))
        })?;
    let meta = lua.create_table()?;
    meta.set("__index", unknown)?;
    lua.globals().set_metatable(Some(meta))
}

/// An error from running the manifest, as a line and a message.
pub(super) fn located(error: &mlua::Error) -> ManifestError {
    let text = match error {
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        mlua::Error::RuntimeError(message) => message.clone(),
        mlua::Error::CallbackError { cause, .. } => return located(cause),
        mlua::Error::MemoryError(_) => {
            return ManifestError::new(None, "the manifest uses too much memory");
        }
        other => other.to_string(),
    };
    if text.contains("resource instruction limit") || text.contains("cannot yield") {
        return ManifestError::new(
            None,
            "the manifest ran too long; it should only list files (a loop that never ends?)",
        );
    }
    // "manifest.lua:4: syntax error near 'is'"
    let prefix = format!("{FILE}:");
    if let Some(rest) = text.split_once(&prefix).map(|(_, rest)| rest)
        && let Some((number, message)) = rest.split_once(':')
        && let Ok(line) = number.trim().parse::<usize>()
    {
        let message = message.trim();
        let message = if matches!(error, mlua::Error::SyntaxError { .. }) {
            format!("this is not valid Pluto: {message}")
        } else {
            message.to_owned()
        };
        return ManifestError::new(Some(line), message);
    }
    ManifestError::new(None, text)
}
