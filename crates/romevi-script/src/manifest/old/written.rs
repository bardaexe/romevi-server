// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A manifest as the text of a `manifest.toml`.

use super::super::Manifest;
use std::fmt::Write;

/// The longest line a list is written in; a longer list has a line for each entry.
const WIDTH: usize = 90;

/// The `manifest.toml` that reads back as `manifest`.
pub(super) fn written(manifest: &Manifest) -> String {
    let one = |key: &str, value: &Option<String>| {
        let line = |text: &String| format!("{key} = {}\n", quoted(text));
        value.as_ref().map(line).unwrap_or_default()
    };
    // A page's `files` as they were written, patterns and all.
    let paged = !manifest.ui_files.is_empty();
    let files = if paged {
        &manifest.ui_files
    } else {
        &manifest.files
    };
    let compatible = match manifest.compatible_mode {
        true => "compatible_mode = true\n",
        false => "",
    };
    // Tables come last: a key below a table's line is the table's.
    let groups = [
        [
            one("description", &manifest.description),
            one("author", &manifest.author),
            one("version", &manifest.version),
        ]
        .concat(),
        [
            compatible.to_owned(),
            list("scripts", &manifest.scripts),
            list("maps", &manifest.maps),
            list("dependencies", &manifest.dependencies),
            list("needs_mods", &manifest.needs_mods),
        ]
        .concat(),
        [
            one("ui_page", &manifest.ui_page),
            list("dui_pages", &manifest.dui_pages),
            list("gfx_movies", &manifest.gfx_movies),
            list("files", files),
            list("ui_sites", &manifest.ui_sites),
        ]
        .concat(),
        list("replace", &manifest.replace),
        permissions(&manifest.permissions),
        data_files(manifest),
    ];
    let shown: Vec<String> = groups.into_iter().filter(|text| !text.is_empty()).collect();
    shown.join("\n")
}

fn permissions(given: &[(String, String)]) -> String {
    let lines = given
        .iter()
        .map(|(name, reason)| format!("{name} = {}\n", quoted(reason)));
    let lines: String = lines.collect();
    match lines.is_empty() {
        true => lines,
        false => format!("[permissions]\n{lines}"),
    }
}

fn data_files(manifest: &Manifest) -> String {
    let tables = manifest.data_files.iter().map(|data| {
        let (file, stands_in) = (quoted(&data.file), quoted(&data.game_name));
        format!("[[data_files]]\nfile = {file}\nas = {stands_in}\n")
    });
    tables.collect::<Vec<_>>().join("\n")
}

/// `key` with its `entries`; nothing without any.
fn list(key: &str, entries: &[String]) -> String {
    if entries.is_empty() {
        return String::new();
    }
    let entries: Vec<String> = entries.iter().map(|entry| quoted(entry)).collect();
    let line = format!("{key} = [{}]\n", entries.join(", "));
    if line.len() <= WIDTH {
        return line;
    }
    let lines: String = entries
        .iter()
        .map(|entry| format!("    {entry},\n"))
        .collect();
    format!("{key} = [\n{lines}]\n")
}

/// `text` as TOML writes it in quotes.
fn quoted(text: &str) -> String {
    let mut quoted = String::from("\"");
    for letter in text.chars() {
        match letter {
            '"' | '\\' => quoted.extend(['\\', letter]),
            letter if letter.is_control() => {
                let _ = write!(quoted, "\\u{:04X}", u32::from(letter));
            }
            letter => quoted.push(letter),
        }
    }
    quoted.push('"');
    quoted
}
