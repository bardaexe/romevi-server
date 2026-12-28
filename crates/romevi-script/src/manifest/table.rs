// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `manifest.toml` itself: its text, its keys in the order they are written, and the value of
//! each, handed to [`Reading`] with its line.

use super::keys::{self, KEYS, Takes, near, takes};
use super::reading::{Entry, Reading};
use super::{List, MAX_ENTRIES, Manifest, ManifestError};
use toml::{
    Spanned,
    de::{DeArray, DeString, DeTable, DeValue},
};

/// The byte order mark a UTF-8 file may begin with.
const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];
/// The keys of a `data_files` entry.
const DATA_FILE_KEYS: [&str; 2] = ["file", "as"];

/// What is wrong at a place in the file.
type Wrong = ManifestError;
type Key<'i> = Spanned<DeString<'i>>;
type Value<'i> = Spanned<DeValue<'i>>;

/// The manifest `bytes` hold.
pub(super) fn read(bytes: &[u8]) -> Result<Manifest, ManifestError> {
    let file = File(text(bytes)?);
    let (table, errors) = DeTable::parse_recoverable(file.0);
    let first = errors
        .iter()
        .min_by_key(|e| e.span().map(|span| span.start));
    if let Some(error) = first {
        return Err(file.not_toml(error));
    }
    let mut reading = Reading::default();
    for (key, value) in entries(table.get_ref()) {
        file.key(&mut reading, key, value)?;
    }
    reading.finish()
}

/// The text of `bytes`, without a byte order mark.
fn text(bytes: &[u8]) -> Result<&str, ManifestError> {
    let bytes = bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes);
    std::str::from_utf8(bytes).map_err(|error| {
        let line = line_of(&bytes[..error.valid_up_to()]);
        let why = "this is not UTF-8 text: save the file as UTF-8 in your editor";
        ManifestError::new(Some(line), why)
    })
}

/// The line that follows `before`, from 1.
fn line_of(before: &[u8]) -> usize {
    before.iter().filter(|&&byte| byte == b'\n').count() + 1
}

/// The entries of `table` in the order they are written: the parser keeps them by name.
fn entries<'t, 'i>(table: &'t DeTable<'i>) -> Vec<(&'t Key<'i>, &'t Value<'i>)> {
    let mut entries: Vec<_> = table.iter().collect();
    entries.sort_by_key(|(key, _)| key.span().start);
    entries
}

/// What a value is, in a sentence.
fn kind(value: &DeValue<'_>) -> &'static str {
    match value {
        DeValue::String(_) => "text",
        DeValue::Integer(_) | DeValue::Float(_) => "a number",
        DeValue::Boolean(_) => "true or false",
        DeValue::Datetime(_) => "a date",
        DeValue::Array(_) => "a list",
        DeValue::Table(_) => "a table",
    }
}

/// The text a value is.
fn quoted<'t>(value: &'t DeValue<'_>) -> Option<&'t str> {
    match value {
        DeValue::String(text) => Some(text.as_ref()),
        _ => None,
    }
}

/// The text of the file being read.
struct File<'i>(&'i str);

impl File<'_> {
    /// `message` at byte `offset`.
    fn at(&self, offset: usize, message: impl Into<String>) -> Wrong {
        ManifestError::new(Some(self.line(offset)), message)
    }

    fn line(&self, offset: usize) -> usize {
        let bytes = self.0.as_bytes();
        line_of(&bytes[..offset.min(bytes.len())])
    }

    /// Why the file is not TOML, in words for whoever wrote the line.
    fn not_toml(&self, error: &toml::de::Error) -> Wrong {
        let Some(span) = error.span() else {
            return ManifestError::new(None, error.message());
        };
        let line = self.line(span.start);
        let written = self.0.lines().nth(line - 1).unwrap_or_default().trim();
        self.at(span.start, explained(error.message(), written))
    }

    /// One key of the manifest.
    fn key(&self, reading: &mut Reading, key: &Key<'_>, value: &Value<'_>) -> Result<(), Wrong> {
        let name = key.get_ref().as_ref();
        let start = key.span().start;
        let wrong = |why: String| self.at(start, why);
        let Some(takes) = takes(name) else {
            return Err(wrong(keys::unknown(name, &KEYS)));
        };
        match (takes, value.get_ref()) {
            (Takes::List(list), DeValue::Array(items)) => {
                let entries = self.names(list, items).map_err(|error| match error.line {
                    Some(_) => error,
                    None => wrong(error.message),
                })?;
                reading.list(list, entries)
            }
            (Takes::Text, DeValue::String(text)) => {
                reading.text(name, text.as_ref().to_owned()).map_err(wrong)
            }
            (Takes::Page, DeValue::String(page)) => {
                reading.page(page.as_ref().to_owned()).map_err(wrong)
            }
            (Takes::Switch, DeValue::Boolean(on)) => {
                reading.manifest.compatible_mode = *on;
                Ok(())
            }
            (Takes::Permissions, DeValue::Table(table)) => self.permissions(reading, table),
            (Takes::DataFiles, DeValue::Array(files)) => self.data_files(reading, files),
            (takes, value) => Err(wrong(wanted(name, takes, value))),
        }
    }

    /// The names in `list`, each with its line.
    fn names(&self, list: List, items: &DeArray<'_>) -> Result<Vec<Entry>, Wrong> {
        let key = list.name();
        if items.len() > MAX_ENTRIES {
            let count = items.len();
            let why = format!("`{key}` lists {count} entries; at most {MAX_ENTRIES}");
            return Err(ManifestError::new(None, why));
        }
        let entry = |(index, item): (usize, &Value<'_>)| match quoted(item.get_ref()) {
            Some(name) => Ok(Entry {
                name: name.to_owned(),
                line: Some(self.line(item.span().start)),
            }),
            None => Err(self.at(
                item.span().start,
                format!(
                    "`{key}` entry {} is {}, not a name in quotes",
                    index + 1,
                    kind(item.get_ref())
                ),
            )),
        };
        items.iter().enumerate().map(entry).collect()
    }

    /// `permissions`: what the resource wants of players, each name with the reason they read.
    fn permissions(&self, reading: &mut Reading, table: &DeTable<'_>) -> Result<(), Wrong> {
        for (key, reason) in entries(table) {
            let name = key.get_ref().as_ref();
            let start = key.span().start;
            if takes(name).is_some() {
                return Err(self.at(start, below(name, "[permissions]")));
            }
            reading
                .permission(name, quoted(reason.get_ref()))
                .map_err(|why| self.at(start, why))?;
        }
        Ok(())
    }

    /// `data_files`: a table for each file.
    fn data_files(&self, reading: &mut Reading, files: &DeArray<'_>) -> Result<(), Wrong> {
        for (index, entry) in files.iter().enumerate() {
            let start = entry.span().start;
            let DeValue::Table(table) = entry.get_ref() else {
                let found = kind(entry.get_ref());
                let why = format!(
                    "`data_files` entry {} is {found}, not {{ file = \"...\", as = \"...\" }}",
                    index + 1
                );
                return Err(self.at(start, why));
            };
            for (key, _) in entries(table) {
                let name = key.get_ref().as_ref();
                if DATA_FILE_KEYS.contains(&name) {
                    continue;
                }
                let why = match takes(name) {
                    Some(_) => below(name, "[[data_files]]"),
                    None => match near(name, DATA_FILE_KEYS) {
                        Some(close) => {
                            format!("`data_files` has no `{name}` (did you mean `{close}`?)")
                        }
                        None => format!("`data_files` has no `{name}`; it has file and as"),
                    },
                };
                return Err(self.at(key.span().start, why));
            }
            let field = |name: &str| table.get(name).and_then(|value| quoted(value.get_ref()));
            let [Some(file), Some(stands_in)] = DATA_FILE_KEYS.map(field) else {
                let why = format!(
                    "`data_files` entry {} needs `file` and `as`, both in quotes",
                    index + 1
                );
                return Err(self.at(start, why));
            };
            reading
                .data_file(file.to_owned(), stands_in)
                .map_err(|why| self.at(start, why))?;
        }
        Ok(())
    }
}

/// What is said of a key of the manifest that is written below a table's line, which makes it
/// the table's.
fn below(name: &str, table: &str) -> String {
    format!("`{name}` is a key of the manifest, not of {table}: write it above the {table} line")
}

/// What the key `name`, which `takes` something else than `value`, is given instead.
fn wanted(name: &str, takes: Takes, value: &DeValue<'_>) -> String {
    let found = kind(value);
    match takes {
        Takes::List(list) => {
            let entry = quoted(value).unwrap_or(list.sample());
            format!("`{name}` takes a list, {name} = [{entry:?}], not {found}")
        }
        Takes::Text => format!("`{name}` takes text in quotes, {name} = \"...\", not {found}"),
        Takes::Page => format!(
            "`{name}` takes a file's name in quotes, {name} = \"ui/index.html\", not {found}"
        ),
        Takes::Switch => format!("`{name}` is true or false, {name} = true, not {found}"),
        Takes::Permissions => format!(
            "`{name}` takes a table, {name} = {{ email = \"We send your receipts there\" }}, not {found}"
        ),
        Takes::DataFiles => format!(
            "`{name}` takes a table for each file, with two brackets: [[{name}]], and below it file and as; not {found}"
        ),
    }
}

/// The parser's `message` about the line `written`, with what it means here where its words do
/// not say it.
fn explained(message: &str, written: &str) -> String {
    if written.starts_with("--") {
        return "a comment begins with #".to_owned();
    }
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let (name, rest) = written.split_at(written.find(|c| !word(c)).unwrap_or(written.len()));
    if !name.is_empty() && rest.trim_start().starts_with(['{', '\'', '"', '(']) {
        let example = match takes(name) {
            Some(Takes::List(list)) => format!("{name} = [{:?}]", list.sample()),
            _ => format!("{name} = \"...\""),
        };
        return format!("a key and its value have a = between them: {example}");
    }
    match message {
        "duplicate key" => {
            "this key or [table] is already in the file: each is written once".to_owned()
        }
        "string values must be quoted" => "text is written in quotes".to_owned(),
        other => format!("this is not valid TOML: {other}"),
    }
}
