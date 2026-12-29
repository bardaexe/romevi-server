// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Small changes to a TOML file's text that leave the rest of it, comments and order included, as
//! the owner wrote it.
use std::collections::BTreeMap;
use toml::{
    Spanned,
    de::{DeTable, DeValue},
};

/// `text` with `key` of `[table]` (nested ones joined by dots) set to `literal`, written in place
/// of the value there, or as a new line of the table, which is added at the end when it is not
/// there. An error when `text` is not TOML or the place holds something else than a table.
pub(crate) fn set(text: &str, table: &str, key: &str, literal: &str) -> Result<String, String> {
    let parsed = DeTable::parse(text).map_err(|error| error.message().to_owned())?;
    let mut place: Option<&DeTable<'_>> = Some(parsed.get_ref());
    for part in table.split('.') {
        place = match place
            .and_then(|within| within.get(part))
            .map(Spanned::get_ref)
        {
            Some(DeValue::Table(inner)) => Some(inner),
            Some(_) => return Err(format!("{table} is not a table")),
            None => None,
        };
    }
    if let Some(value) = place.and_then(|within| within.get(key)) {
        let span = value.span();
        return Ok(format!(
            "{}{literal}{}",
            &text[..span.start],
            &text[span.end..]
        ));
    }
    let line = format!("{} = {literal}\n", bare_or_quoted(key));
    match after_header(text, table) {
        Some(at) => Ok(format!("{}{line}{}", &text[..at], &text[at..])),
        None => {
            let gap = if text.is_empty() || text.ends_with('\n') {
                ""
            } else {
                "\n"
            };
            Ok(format!("{text}{gap}\n[{table}]\n{line}"))
        }
    }
}

/// The lines of `[table]` and of the tables below it, with their headers, as they stand in `text`.
pub(crate) fn tables(text: &str, table: &str) -> String {
    let mut kept = String::new();
    let mut inside = false;
    for line in text.split_inclusive('\n') {
        if let Some(name) = header(line) {
            inside = name == table
                || name
                    .strip_prefix(table)
                    .is_some_and(|rest| rest.starts_with('.'));
        }
        if inside {
            kept.push_str(line);
        }
    }
    if !kept.is_empty() && !kept.ends_with('\n') {
        kept.push('\n');
    }
    kept
}

/// What `text` says, by its tables and keys at the top: each value in one form, however it was
/// written, to be compared.
pub(crate) fn top_level(text: &str) -> Result<BTreeMap<String, String>, String> {
    let parsed = DeTable::parse(text).map_err(|error| error.message().to_owned())?;
    let entries = parsed.get_ref().iter();
    let entries = entries.map(|(key, value)| (key.get_ref().to_string(), plain(value.get_ref())));
    Ok(entries.collect())
}

/// `value` in one form, whatever the order of its keys and the way they are written.
fn plain(value: &DeValue<'_>) -> String {
    match value {
        DeValue::Table(table) => {
            let entries = table.iter();
            let entries: BTreeMap<String, String> = entries
                .map(|(key, value)| (key.get_ref().to_string(), plain(value.get_ref())))
                .collect();
            format!("{entries:?}")
        }
        DeValue::Array(list) => {
            let list: Vec<String> = list.iter().map(|value| plain(value.get_ref())).collect();
            format!("{list:?}")
        }
        DeValue::String(text) => format!("{text:?}"),
        other => format!("{other:?}"),
    }
}

/// The keys of `text`, each with its table (`network.relay_secret`), and whether each has a value
/// that is not empty text. Never the values.
pub(crate) fn keys(text: &str) -> Result<Vec<(String, String, bool)>, String> {
    fn walk(prefix: &str, table: &DeTable<'_>, found: &mut Vec<(String, String, bool)>) {
        for (key, value) in table {
            let name = key.get_ref().as_ref();
            match value.get_ref() {
                DeValue::Table(inner) => {
                    let below = match prefix.is_empty() {
                        true => name.to_owned(),
                        false => format!("{prefix}.{name}"),
                    };
                    walk(&below, inner, found);
                }
                other => {
                    let set = other.as_str().is_none_or(|text| !text.trim().is_empty());
                    found.push((prefix.to_owned(), name.to_owned(), set));
                }
            }
        }
    }
    let parsed = DeTable::parse(text).map_err(|error| error.message().to_owned())?;
    let mut found = Vec::new();
    walk("", parsed.get_ref(), &mut found);
    Ok(found)
}

/// The name in a line that is a table's header (`[a.b]  # words`).
fn header(line: &str) -> Option<&str> {
    let line = line.trim_start();
    // `[[list of tables]]` is no table here.
    let rest = line
        .strip_prefix('[')
        .filter(|rest| !rest.starts_with('['))?;
    let (name, after) = rest.split_once(']')?;
    let after = after.trim_start();
    (after.is_empty() || after.starts_with('#')).then(|| name.trim())
}

/// Where the line after `[table]`'s header begins, when the text ends that line.
fn after_header(text: &str, table: &str) -> Option<usize> {
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        at += line.len();
        if header(line) == Some(table) && line.ends_with('\n') {
            return Some(at);
        }
    }
    None
}

/// `key` as TOML writes it.
fn bare_or_quoted(key: &str) -> String {
    let bare = !key.is_empty()
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
    match bare {
        true => key.to_owned(),
        false => crate::config::typed::string(key),
    }
}
