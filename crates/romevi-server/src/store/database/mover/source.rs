// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The tables of the SQLite file as another database is to make them. SQLite lets any column hold
//! any value, so what a column holds is taken from its values, and from its declared type only
//! when it has none.

use crate::store::database::{
    Kind,
    tables::{Column, Holds, MAX_KEY_LENGTH, Preset, Table, index_name},
    text::{has_word, quoted},
};
use anyhow::{Context, bail, ensure};
use rusqlite::{Connection, types::ValueRef};
use std::collections::BTreeSet;

/// `Storage`'s table, which stays in the file.
const STORAGE: &str = "resource_kvp";
/// The most characters of all texts of one key together, in MySQL.
const KEY_TOGETHER: u32 = 768;
/// The length a text in a key gets when its values are shorter.
const USUAL_KEY: u32 = 255;

/// An index: its columns, and whether it holds each value once.
#[derive(Debug)]
struct Index {
    columns: Vec<String>,
    unique: bool,
}

/// Columns that point at another table's.
#[derive(Debug, Default)]
struct Foreign {
    columns: Vec<String>,
    table: String,
    /// Empty: that table's key.
    theirs: Vec<String>,
    on_update: String,
    on_delete: String,
}

/// A table of the file, and how the other database makes it.
#[derive(Debug)]
pub(super) struct Source {
    /// As the file names it, and its columns.
    name: String,
    columns: Vec<String>,
    pub table: Table,
    indexes: Vec<Index>,
    foreign: Vec<Foreign>,
    /// The other tables' keys, for [`Foreign::theirs`].
    keys: Vec<(String, Vec<String>)>,
}

impl Source {
    /// The query that reads its rows.
    pub(super) fn select(&self) -> String {
        let columns: Vec<String> = self.columns.iter().map(|name| quoted(name)).collect();
        format!("SELECT {} FROM {}", columns.join(", "), quoted(&self.name))
    }

    /// The statements that follow once every table is filled: indexes, what points where, and
    /// where PostgreSQL goes on counting.
    pub(super) fn after(&self, kind: Kind) -> Vec<String> {
        let list = |names: &[String]| {
            let names: Vec<String> = names.iter().map(|name| quoted(name)).collect();
            names.join(", ")
        };
        let table = quoted(&self.table.name);
        let mut out = Vec::new();
        for index in &self.indexes {
            let names: Vec<&str> = index.columns.iter().map(String::as_str).collect();
            let unique = if index.unique { "UNIQUE " } else { "" };
            out.push(format!(
                "CREATE {unique}INDEX {} ON {table} ({})",
                quoted(&index_name(&self.table.name, &names)),
                list(&index.columns)
            ));
        }
        for foreign in &self.foreign {
            let key = self.keys.iter().find(|(name, _)| *name == foreign.table);
            let theirs = match foreign.theirs.is_empty() {
                true => key.map(|(_, key)| key.as_slice()).unwrap_or_default(),
                false => &foreign.theirs,
            };
            out.push(format!(
                "ALTER TABLE {table} ADD FOREIGN KEY ({}) REFERENCES {} ({}) ON UPDATE {} ON DELETE {}",
                list(&foreign.columns),
                quoted(&foreign.table),
                list(theirs),
                foreign.on_update,
                foreign.on_delete
            ));
        }
        let id = self.table.columns.iter().find(|c| c.holds == Holds::Id);
        if let (Kind::Postgres, Some(id)) = (kind, id) {
            let (name, column) = (&self.table.name, quoted(&id.name));
            let text = |text: &str| text.replace('\'', "''");
            out.push(format!(
                "SELECT setval(pg_get_serial_sequence('{}', '{}'), GREATEST(MAX({column}), 1), MAX({column}) IS NOT NULL) FROM {table}",
                text(&quoted(name)),
                text(&id.name)
            ));
        }
        out
    }
}

/// The tables to move, and in `left_out` what is not moved.
pub(super) fn sources(
    db: &Connection,
    kind: Kind,
    left_out: &mut Vec<String>,
) -> anyhow::Result<Vec<Source>> {
    let mut list = Vec::new();
    let mut prepared = db.prepare(
        "SELECT type, name, COALESCE(sql, '') FROM sqlite_master WHERE type <> 'index' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY name",
    )?;
    let found = prepared.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    for entry in found {
        let (what, name, sql): (String, String, String) = entry?;
        if name == STORAGE {
            continue;
        }
        if what != "table" || has_word(Kind::Sqlite, &sql, "VIRTUAL") {
            let what = if what == "table" {
                "virtual table"
            } else {
                &what
            };
            left_out.push(format!("the {what} {name}"));
            continue;
        }
        if has_word(Kind::Sqlite, &sql, "CHECK") {
            left_out.push(format!("the CHECK rules of the table {name}"));
        }
        let source = source(db, (&name, kind), left_out)
            .with_context(|| format!("reading the table {name}"))?;
        list.push(source);
    }
    let keys: Vec<(String, Vec<String>)> = list.iter().map(key_of).collect();
    let mut seen = BTreeSet::new();
    for source in &mut list {
        source.keys.clone_from(&keys);
        ensure!(
            seen.insert(source.table.name.to_ascii_lowercase()),
            "two tables have the name {} but for capitals",
            source.table.name
        );
    }
    Ok(list)
}

/// A table's name and the columns of its key.
fn key_of(source: &Source) -> (String, Vec<String>) {
    let key = source.table.columns.iter();
    let key = key.filter(|column| column.primary_key || column.holds == Holds::Id);
    let key = key.map(|column| column.name.clone()).collect();
    (source.table.name.clone(), key)
}

/// A name as the other database is to have it. PostgreSQL reads a name without quotes in small
/// letters, as scripts write them, so it gets them so.
fn renamed(name: &str, kind: Kind) -> String {
    match kind {
        Kind::Postgres => name.to_lowercase(),
        _ => name.to_owned(),
    }
}

fn source(
    db: &Connection,
    (name, kind): (&str, Kind),
    left_out: &mut Vec<String>,
) -> anyhow::Result<Source> {
    /// A column as the file declares it: name, type, not null, default, place in the key, and
    /// whether it is computed.
    type Declared = (String, String, bool, Option<String>, i64, i64);
    let declared: Vec<Declared> = db
        .prepare(
            "SELECT name, type, \"notnull\", dflt_value, pk, hidden FROM pragma_table_xinfo(?1)",
        )?
        .query_map([name], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let keys = declared.iter().filter(|column| column.4 > 0).count();
    let mut names = Vec::new();
    let mut columns = Vec::new();
    for (column, declared, not_null, default, key, hidden) in declared {
        if hidden != 0 {
            left_out.push(format!("the computed column {name}.{column}"));
            continue;
        }
        let holds = if key > 0 && keys == 1 && declared.eq_ignore_ascii_case("INTEGER") {
            Holds::Id
        } else {
            holds(db, (name, &column), &declared)?
        };
        let preset = default.as_deref().filter(|_| holds != Holds::Id);
        let preset = preset.and_then(|text| {
            let preset = preset_of(text, holds);
            if preset.is_none() && !text.eq_ignore_ascii_case("NULL") {
                left_out.push(format!("the default {text} of {name}.{column}"));
            }
            preset
        });
        columns.push(Column {
            not_null: not_null || (key > 0 && holds != Holds::Id),
            primary_key: key > 0 && holds != Holds::Id,
            default: preset,
            ..Column::plain(&renamed(&column, kind), holds)
        });
        names.push(column);
    }
    let mut source = Source {
        name: name.to_owned(),
        columns: names,
        table: Table {
            name: renamed(name, kind),
            columns,
        },
        indexes: indexes(db, (name, kind), left_out)?,
        foreign: foreign(db, (name, kind))?,
        keys: Vec::new(),
    };
    if kind == Kind::Mysql {
        fit_keys(db, &mut source)?;
    }
    Ok(source)
}

/// What the values of a column are, or its declared type says when it has none.
fn holds(db: &Connection, (table, column): (&str, &str), declared: &str) -> anyhow::Result<Holds> {
    let (table, name) = (quoted(table), quoted(column));
    let kinds: BTreeSet<String> = db
        .prepare(&format!(
            "SELECT DISTINCT typeof({name}) FROM {table} WHERE {name} IS NOT NULL"
        ))?
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    let has = |kind: &str| kinds.contains(kind);
    if has("blob") {
        ensure!(
            kinds.len() == 1,
            "the column {column} holds blobs and other values, which no other database takes in one column"
        );
        return Ok(Holds::Bytes);
    }
    let declared = declared.to_ascii_uppercase();
    let says = |words: &[&str]| words.iter().any(|word| declared.contains(word));
    let number = says(&["REAL", "FLOA", "DOUB"]);
    Ok(if has("text") {
        Holds::Text
    } else if has("real") || (has("integer") && number) {
        Holds::Number
    } else if has("integer") || says(&["INT", "BOOL"]) {
        Holds::Integer
    } else if number || says(&["DEC", "NUM"]) {
        Holds::Number
    } else if says(&["BLOB"]) {
        Holds::Bytes
    } else {
        Holds::Text
    })
}

/// A default the file declares, if every database has it.
fn preset_of(text: &str, holds: Holds) -> Option<Preset> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("CURRENT_TIMESTAMP") {
        return (holds == Holds::Text).then_some(Preset::NowAsText);
    }
    let word = match text.to_ascii_uppercase().as_str() {
        "TRUE" => "1",
        "FALSE" => "0",
        _ => text,
    };
    let quoted = word
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        .map(|inner| inner.replace("''", "'"));
    let whole = word.parse::<i64>().ok();
    let number = word.parse::<f64>().ok().filter(|number| number.is_finite());
    match holds {
        Holds::Integer | Holds::Boolean => whole.map(Preset::Integer),
        Holds::Number => number.map(Preset::Number),
        Holds::Text => match quoted {
            Some(inner) => Some(Preset::Text(inner)),
            None => number.map(|_| Preset::Text(word.to_owned())),
        },
        Holds::Id | Holds::Time | Holds::Bytes => None,
    }
}

/// The indexes besides the key's.
fn indexes(
    db: &Connection,
    (table, kind): (&str, Kind),
    left_out: &mut Vec<String>,
) -> anyhow::Result<Vec<Index>> {
    let found: Vec<(String, bool, String, bool)> = db
        .prepare("SELECT name, \"unique\", origin, partial FROM pragma_index_list(?1)")?
        .query_map([table], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut list: Vec<Index> = Vec::new();
    for (name, unique, origin, partial) in found {
        if origin == "pk" {
            continue;
        }
        let columns: Vec<Option<String>> = db
            .prepare("SELECT name FROM pragma_index_info(?1) ORDER BY seqno")?
            .query_map([&name], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        let columns: Option<Vec<String>> = columns
            .into_iter()
            .map(|column| column.map(|column| renamed(&column, kind)))
            .collect();
        match columns {
            Some(columns) if !partial => {
                // The same columns twice: once is enough, unique when either is.
                match list.iter_mut().find(|index| index.columns == columns) {
                    Some(same) => same.unique |= unique,
                    None => list.push(Index { columns, unique }),
                }
            }
            _ => left_out.push(format!(
                "the index {name} of the table {table} (it covers only some rows, or a computed value)"
            )),
        }
    }
    Ok(list)
}

fn foreign(db: &Connection, (table, kind): (&str, Kind)) -> anyhow::Result<Vec<Foreign>> {
    let mut list: Vec<(i64, Foreign)> = Vec::new();
    let mut prepared = db.prepare(
        "SELECT id, \"table\", \"from\", \"to\", on_update, on_delete FROM pragma_foreign_key_list(?1) ORDER BY id, seq",
    )?;
    let mut rows = prepared.query([table])?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        if list.last().is_none_or(|(last, _)| *last != id) {
            let foreign = Foreign {
                table: renamed(&row.get::<_, String>(1)?, kind),
                on_update: row.get(4)?,
                on_delete: row.get(5)?,
                ..Foreign::default()
            };
            list.push((id, foreign));
        }
        let Some((_, foreign)) = list.last_mut() else {
            continue;
        };
        foreign
            .columns
            .push(renamed(&row.get::<_, String>(2)?, kind));
        if let ValueRef::Text(theirs) = row.get_ref(3)? {
            foreign
                .theirs
                .push(renamed(std::str::from_utf8(theirs)?, kind));
        }
    }
    Ok(list.into_iter().map(|(_, foreign)| foreign).collect())
}

/// MySQL takes texts into a key only with a length, and only so many characters in one key.
fn fit_keys(db: &Connection, source: &mut Source) -> anyhow::Result<()> {
    let (_, key) = key_of(source);
    let mut groups: Vec<Vec<String>> = vec![key];
    groups.extend(source.indexes.iter().map(|index| index.columns.clone()));
    groups.extend(source.foreign.iter().map(|foreign| foreign.columns.clone()));
    for (place, column) in source.table.columns.iter_mut().enumerate() {
        let sharing = groups.iter().filter(|group| group.contains(&column.name));
        let Some(most) = sharing.map(Vec::len).max() else {
            continue;
        };
        if column.holds == Holds::Bytes {
            bail!(
                "the column {} holds blobs and is in a key, which MySQL does not take",
                column.name
            );
        }
        if column.holds != Holds::Text {
            continue;
        }
        let allowed = (KEY_TOGETHER / u32::try_from(most)?).min(MAX_KEY_LENGTH);
        let name = quoted(&source.columns[place]);
        let sql = format!(
            "SELECT COALESCE(MAX(length({name})), 0) FROM {}",
            quoted(&source.name)
        );
        let longest: u32 = db.query_row(&sql, [], |row| row.get(0))?;
        ensure!(
            longest <= allowed,
            "the column {} is in a key and has a text of {longest} characters; MySQL takes up to {allowed} there",
            column.name
        );
        column.length = Some(longest.max(USUAL_KEY.min(allowed)));
    }
    Ok(())
}
