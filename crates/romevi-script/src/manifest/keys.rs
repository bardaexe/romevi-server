// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The keys a manifest has: the ones that are gone, the closest one to a mistyped key, and
//! what a value of each may be.

use romevi_session::nui;
use romevi_session::resource::{check_name, check_path};

/// What a key that is no more says instead of "unknown key".
pub(super) fn gone(key: &str) -> Option<String> {
    Some(match key {
        "server_scripts" | "server_script" => {
            format!("'{key}' is now '{}'", key.replacen("server_", "", 1))
        }
        "shared_scripts" | "shared_script" => {
            format!("'{key}' is gone: list those scripts first in 'scripts'")
        }
        "client_scripts" | "client_script" | "legacy_client_scripts" => format!(
            "'{key}' is gone: a resource's scripts run on the server, and what runs in players' \
             games is an in-game function"
        ),
        _ => return None,
    })
}

/// The edits a key may be off by and still be suggested, however short.
const MIN_NEAR_EDITS: usize = 2;
/// A longer key may be off by one edit for every this many characters.
const CHARS_PER_EDIT: usize = 4;

/// The closest of `names` to a mistyped key, if one is near.
pub(super) fn near<'a>(key: &str, names: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    names
        .into_iter()
        .map(|name| (distance(key, name), name))
        .filter(|(edits, name)| *edits <= MIN_NEAR_EDITS.max(name.len() / CHARS_PER_EDIT))
        .min()
        .map(|(_, name)| name)
}

pub(super) fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(previous + usize::from(ca != *cb));
            previous = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// What a Lua value is, in a sentence.
pub(super) fn kind(value: &mlua::Value) -> &'static str {
    match value {
        mlua::Value::Nil => "nothing (nil)",
        mlua::Value::Boolean(_) => "a boolean",
        mlua::Value::Integer(_) | mlua::Value::Number(_) => "a number",
        mlua::Value::Table(_) => "a table",
        mlua::Value::Function(_) => "a function",
        _ => "a value of another kind",
    }
}

/// One entry of a list, checked: why it cannot be used, if it cannot.
pub(super) fn check(list: &str, value: &str) -> Result<(), String> {
    match list {
        "dependencies" => check_name(value).map_err(|why| format!("in `dependencies`, {why}")),
        "needs_mods" => check_name(value).map_err(|why| format!("in `needs_mods`, {why}")),
        "replace" => super::streamed::check_replace(value),
        "maps" => super::streamed::check_map(value),
        _ => check_path(value).map_err(|why| format!("in `{list}`, {why}")),
    }
}

/// A `files` entry as a page's file or pattern (`ui/**/*.png`): looser than a script's path.
pub(super) fn check_page_file(value: &str) -> Result<(), String> {
    let plain = value.replace('*', "x");
    if value.contains("***") || plain.is_empty() {
        return Err(format!(
            "in `files`, `{value}` is not a pattern ROME VI reads"
        ));
    }
    nui::check_path(&plain).map_err(|why| format!("in `files`, {why}"))
}
