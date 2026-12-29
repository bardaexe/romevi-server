// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A table described once and made in any of the databases: `Database.CreateTable`, and the
//! tables an owner moves from SQLite to another database (`super::mover`).

use super::{
    Kind,
    text::{literal, quoted},
};
use serde::Deserialize;

/// The longest text column that may be a key or be indexed, in characters: MySQL's keys take
/// 3072 bytes, and a character up to four.
pub(crate) const MAX_KEY_LENGTH: u32 = 512;
/// The longest text column with a length of its own.
pub(crate) const MAX_TEXT_LENGTH: u32 = 16_383;
/// The longest name every database takes, in bytes (PostgreSQL's).
const MAX_NAME: usize = 63;
/// The most columns of a table.
const MAX_COLUMNS: usize = 256;

/// What a column holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Holds {
    /// A whole number the database counts up by itself, the table's key.
    Id,
    Integer,
    Number,
    Text,
    /// Kept as 1 or 0.
    Boolean,
    /// A date and time in UTC, `2026-12-31 23:59:59` in and out.
    Time,
    /// Bytes: only in tables that were moved.
    #[serde(skip)]
    Bytes,
}

/// What a column is when a row does not say.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub(crate) enum Preset {
    Boolean(bool),
    Integer(i64),
    Number(f64),
    /// `now` for a [`Holds::Time`] column is the time of the row.
    Text(String),
    /// The time of the row in a text column: only in tables that were moved.
    #[serde(skip)]
    NowAsText,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Column {
    pub name: String,
    #[serde(rename = "type")]
    pub holds: Holds,
    /// The most characters of a text; none for any length.
    #[serde(default)]
    pub length: Option<u32>,
    #[serde(default)]
    pub not_null: bool,
    /// Part of the table's key.
    #[serde(default)]
    pub primary_key: bool,
    #[serde(default)]
    pub unique: bool,
    #[serde(default)]
    pub index: bool,
    #[serde(default)]
    pub default: Option<Preset>,
}

impl Column {
    /// A column with nothing said of it but what it holds.
    pub(crate) fn plain(name: &str, holds: Holds) -> Self {
        Self {
            name: name.to_owned(),
            holds,
            length: None,
            not_null: false,
            primary_key: false,
            unique: false,
            index: false,
            default: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Table {
    pub name: String,
    pub columns: Vec<Column>,
}

impl Table {
    /// The table a script describes, or what is wrong with it.
    pub(crate) fn described(name: String, columns: serde_json::Value) -> Result<Self, String> {
        let columns: Vec<Column> =
            serde_json::from_value(columns).map_err(|error| error.to_string())?;
        let table = Self { name, columns };
        table.check()?;
        Ok(table)
    }

    fn check(&self) -> Result<(), String> {
        portable_name(&self.name)?;
        if self.columns.is_empty() || self.columns.len() > MAX_COLUMNS {
            return Err(format!("a table has 1 to {MAX_COLUMNS} columns"));
        }
        let mut seen = std::collections::BTreeSet::new();
        for column in &self.columns {
            portable_name(&column.name)?;
            if !seen.insert(column.name.as_str()) {
                return Err(format!("the column {} is there twice", column.name));
            }
            check_column(column).map_err(|why| format!("the column {}: {why}", column.name))?;
        }
        let ids = self.columns.iter().filter(|c| c.holds == Holds::Id);
        let keys = self.columns.iter().filter(|c| c.primary_key);
        match (ids.count(), keys.count()) {
            (0, _) | (1, 0) => Ok(()),
            (1, _) => Err("a column of type id is the whole key: leave primaryKey out".into()),
            _ => Err("a table has one column of type id at most".into()),
        }
    }

    /// The statements that make it in a database of `kind`.
    pub(crate) fn statements(&self, kind: Kind) -> Vec<String> {
        let mut parts: Vec<String> = self.columns.iter().map(|c| line(c, kind)).collect();
        let key = self.names(|column| column.primary_key);
        if !key.is_empty() {
            parts.push(format!("PRIMARY KEY ({})", key.join(", ")));
        }
        for name in self.names(|column| column.unique) {
            parts.push(format!("UNIQUE ({name})"));
        }
        let options = match kind {
            // Text compares as in the other databases: by its characters, not by their case.
            Kind::Mysql => " ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin",
            Kind::Sqlite | Kind::Postgres => "",
        };
        let table = quoted(&self.name);
        let mut list = vec![format!(
            "CREATE TABLE {table} ({}){options}",
            parts.join(", ")
        )];
        for column in self.columns.iter().filter(|column| column.index) {
            // An index's name is the database's own in PostgreSQL and SQLite, not the table's.
            let index = index_name(&self.name, &[column.name.as_str()]);
            let (index, column) = (quoted(&index), quoted(&column.name));
            list.push(format!("CREATE INDEX {index} ON {table} ({column})"));
        }
        list
    }

    /// The names, in quotes, of the columns that are `wanted`.
    fn names(&self, wanted: impl Fn(&Column) -> bool) -> Vec<String> {
        let columns = self.columns.iter().filter(|column| wanted(column));
        columns.map(|column| quoted(&column.name)).collect()
    }
}

/// `<table>_<columns>_idx`; a long one is cut and told apart by a hash.
pub(crate) fn index_name(table: &str, columns: &[&str]) -> String {
    const SUFFIX: &str = "_idx";
    /// How much of a long name stays, before the hash's 8 characters and the suffix.
    const KEPT: usize = 48;
    let whole = format!("{table}_{}{SUFFIX}", columns.join("_"));
    if whole.len() <= MAX_NAME {
        return whole;
    }
    let hash = blake3::hash(whole.as_bytes()).to_hex();
    let start = (0..=KEPT).rev().find(|at| whole.is_char_boundary(*at));
    format!("{}_{}{SUFFIX}", &whole[..start.unwrap_or(0)], &hash[..8])
}

/// Whether `name` means the same in every database, with quotes or without.
pub(crate) fn portable_name(name: &str) -> Result<(), String> {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_';
    let starts = name.starts_with(|c: char| c.is_ascii_lowercase() || c == '_');
    if starts && name.len() <= MAX_NAME && name.bytes().all(plain) {
        return Ok(());
    }
    Err(format!(
        "the name {name} is not one every database takes: 1 to {MAX_NAME} small letters, digits and _, not beginning with a digit"
    ))
}

fn check_column(column: &Column) -> Result<(), String> {
    let keyed = column.primary_key || column.unique || column.index;
    match (column.holds, column.length) {
        (Holds::Text, None) if keyed => {
            return Err(format!(
                "a text that is a key, unique or indexed needs a length, 1 to {MAX_KEY_LENGTH}"
            ));
        }
        (Holds::Text, Some(length)) => {
            let most = if keyed {
                MAX_KEY_LENGTH
            } else {
                MAX_TEXT_LENGTH
            };
            if !(1..=most).contains(&length) {
                return Err(format!("its length is 1 to {most}"));
            }
        }
        (_, Some(_)) => return Err("only a text has a length".into()),
        _ => {}
    }
    if column.holds == Holds::Id && (keyed || column.default.is_some()) {
        return Err("a column of type id is the key already, and counts by itself".into());
    }
    let fits = match (&column.default, column.holds) {
        (None, _)
        | (Some(Preset::Boolean(_)), Holds::Boolean)
        | (Some(Preset::Integer(_)), Holds::Integer | Holds::Number)
        | (Some(Preset::Number(_)), Holds::Number)
        | (Some(Preset::Text(_)), Holds::Text) => true,
        (Some(Preset::Text(text)), Holds::Time) => text == "now",
        _ => false,
    };
    if fits {
        Ok(())
    } else {
        Err("its default is no value of its type (a time takes 'now')".into())
    }
}

/// A column's line in `CREATE TABLE`.
fn line(column: &Column, kind: Kind) -> String {
    let name = quoted(&column.name);
    if column.holds == Holds::Id {
        return match kind {
            Kind::Sqlite => format!("{name} INTEGER PRIMARY KEY"),
            Kind::Mysql => format!("{name} BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY"),
            Kind::Postgres => {
                format!("{name} BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY")
            }
        };
    }
    let mut line = format!("{name} {}", declared(column, kind));
    // Every database but SQLite says it of a key by itself.
    if column.not_null || column.primary_key {
        line.push_str(" NOT NULL");
    }
    if let Some(default) = &column.default {
        line.push_str(&format!(" DEFAULT {}", default_of(default, column, kind)));
    }
    if let (Kind::Sqlite, Some(length)) = (kind, column.length) {
        line.push_str(&format!(" CHECK (length({name}) <= {length})"));
    }
    line
}

/// The type a database of `kind` has for a column.
fn declared(column: &Column, kind: Kind) -> String {
    let [sqlite, mysql, postgres] = match (column.holds, column.length) {
        (Holds::Id | Holds::Integer, _) => ["INTEGER", "BIGINT", "BIGINT"],
        (Holds::Number, _) => ["REAL", "DOUBLE", "DOUBLE PRECISION"],
        (Holds::Text, Some(length)) if kind != Kind::Sqlite => {
            return format!("VARCHAR({length})");
        }
        (Holds::Text, _) => ["TEXT", "LONGTEXT", "TEXT"],
        (Holds::Boolean, _) => ["INTEGER", "SMALLINT", "SMALLINT"],
        (Holds::Time, _) => ["TEXT", "DATETIME", "TIMESTAMP(0)"],
        (Holds::Bytes, _) => ["BLOB", "LONGBLOB", "BYTEA"],
    };
    match kind {
        Kind::Sqlite => sqlite,
        Kind::Mysql => mysql,
        Kind::Postgres => postgres,
    }
    .to_owned()
}

fn default_of(default: &Preset, column: &Column, kind: Kind) -> String {
    match default {
        Preset::Boolean(yes) => i64::from(*yes).to_string(),
        Preset::Integer(whole) => whole.to_string(),
        Preset::Number(number) => format!("{number:?}"),
        Preset::Text(_) if column.holds == Holds::Time => "CURRENT_TIMESTAMP".to_owned(),
        Preset::NowAsText => match kind {
            Kind::Sqlite => "CURRENT_TIMESTAMP",
            Kind::Mysql => "(DATE_FORMAT(CURRENT_TIMESTAMP, '%Y-%m-%d %H:%i:%s'))",
            Kind::Postgres => "to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS')",
        }
        .to_owned(),
        // MySQL takes a long text's default only as an expression.
        Preset::Text(text) if kind == Kind::Mysql && column.length.is_none() => {
            format!("({})", literal(text))
        }
        Preset::Text(text) => literal(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn accounts() -> Table {
        let columns = json!([
            { "name": "id", "type": "id" },
            { "name": "account", "type": "text", "length": 64, "notNull": true, "unique": true },
            { "name": "balance", "type": "integer", "default": 0, "index": true },
            { "name": "note", "type": "text", "default": "it's" },
            { "name": "opened", "type": "time", "default": "now" },
        ]);
        Table::described("bank_accounts".into(), columns).unwrap()
    }

    #[test]
    fn one_description_makes_the_table_in_each_database() {
        assert_eq!(
            accounts().statements(Kind::Sqlite),
            [
                "CREATE TABLE \"bank_accounts\" (\"id\" INTEGER PRIMARY KEY, \"account\" TEXT NOT NULL CHECK (length(\"account\") <= 64), \"balance\" INTEGER DEFAULT 0, \"note\" TEXT DEFAULT 'it''s', \"opened\" TEXT DEFAULT CURRENT_TIMESTAMP, UNIQUE (\"account\"))",
                "CREATE INDEX \"bank_accounts_balance_idx\" ON \"bank_accounts\" (\"balance\")",
            ]
        );
        let mysql = &accounts().statements(Kind::Mysql)[0];
        for part in [
            "\"id\" BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY",
            "\"account\" VARCHAR(64) NOT NULL",
            "\"note\" LONGTEXT DEFAULT ('it''s')",
            "\"opened\" DATETIME DEFAULT CURRENT_TIMESTAMP",
            "COLLATE=utf8mb4_bin",
        ] {
            assert!(mysql.contains(part), "{part}: {mysql}");
        }
        let postgres = &accounts().statements(Kind::Postgres)[0];
        assert!(postgres.contains("\"id\" BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY"));
        assert!(postgres.contains("\"opened\" TIMESTAMP(0) DEFAULT CURRENT_TIMESTAMP"));
    }

    #[test]
    fn what_not_every_database_takes_is_refused() {
        let refused = |name: &str, columns| Table::described(name.into(), columns).unwrap_err();
        let plain = json!([{ "name": "a", "type": "integer" }]);
        assert!(refused("Bank", plain.clone()).contains("small letters"));
        assert!(refused("1bank", plain).contains("small letters"));
        assert!(refused("a", json!([])).contains("columns"));
        for (column, why) in [
            (
                json!({ "name": "a", "type": "text", "unique": true }),
                "needs a length",
            ),
            (
                json!({ "name": "a", "type": "integer", "length": 3 }),
                "only a text",
            ),
            (
                json!({ "name": "a", "type": "integer", "default": "x" }),
                "default",
            ),
            (
                json!({ "name": "a", "type": "id", "primaryKey": true }),
                "already",
            ),
            (json!({ "name": "a", "type": "blob" }), "unknown variant"),
            (
                json!({ "name": "a", "type": "integer", "nullable": true }),
                "unknown field",
            ),
        ] {
            let said = refused("t", json!([column]));
            assert!(said.contains(why), "{said}");
        }
        let twice = json!([{ "name": "a", "type": "id" }, { "name": "a", "type": "integer" }]);
        assert!(refused("t", twice).contains("twice"));
    }

    #[test]
    fn a_long_index_name_is_cut_and_stays_its_own() {
        let one = index_name(&"t".repeat(60), &["a"]);
        let two = index_name(&"t".repeat(60), &["b"]);
        assert!(one.len() <= MAX_NAME && one != two);
        assert_eq!(index_name("a", &["b", "c"]), "a_b_c_idx");
    }

    #[test]
    fn sqlite_takes_the_statements() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        for sql in accounts().statements(Kind::Sqlite) {
            db.execute(&sql, []).unwrap();
        }
    }
}
