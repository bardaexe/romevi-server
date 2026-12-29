// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `romevi-server database move`: the resources' tables from SQLite (`db/framework.sqlite`) to
//! the MySQL, MariaDB or PostgreSQL database the settings name. The SQLite file is only read. A
//! table whose name is taken there stops the move before anything is written, and when it fails
//! later, the tables it made are taken away again. At the end every table is read back, and its
//! rows compared with those that were sent.

use super::{
    Kind, Options,
    bulk::{Bulk, Cell, Filling, hex},
    tables::{Holds, Table},
    text::quoted,
};
use crate::store::scripts;
use anyhow::{Context, bail, ensure};
use rusqlite::{Connection, OpenFlags, types::ValueRef};

mod source;
use source::{Source, sources};

/// What a move did.
#[derive(Debug, Default)]
pub struct Moved {
    /// Each table and how many rows it has.
    pub tables: Vec<(String, u64)>,
    /// What the other database has no equal for, and was left out.
    pub left_out: Vec<String>,
}

/// Moves the tables; `say` hears of each step.
pub fn move_tables(options: &Options, say: &mut dyn FnMut(&str)) -> anyhow::Result<Moved> {
    if options.kind == Kind::Sqlite {
        bail!(
            "[database] in server.toml still says SQLite: set type, host, name and user (and password in secrets.toml) to the database the tables go to, then run this again"
        );
    }
    let file = &options.file;
    ensure!(
        file.is_file(),
        "there is no {}: this server has no SQLite tables to move",
        file.display()
    );
    // Whatever is still in the write-ahead log is read too.
    drop(scripts::connection(file).with_context(|| file.display().to_string())?);
    let db = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    // One state of the whole file, from the first read to the last.
    db.execute_batch("BEGIN")?;
    let mut moved = Moved::default();
    let sources = sources(&db, options.kind, &mut moved.left_out)?;
    if sources.is_empty() {
        return Ok(moved);
    }
    let mut into = Bulk::connect(options)?;
    say(&format!("{} tables to {}", sources.len(), options.place()));
    names_are_free(&mut into, &sources)?;
    if options.kind == Kind::Mysql {
        // A row whose id is 0 keeps it.
        into.execute(
            "SET SESSION sql_mode = CONCAT(@@SESSION.sql_mode, ',NO_AUTO_VALUE_ON_ZERO')",
        )?;
    }
    let mut made = Vec::new();
    let done = carry(&db, &mut into, &sources, (&mut made, &mut moved, say));
    if let Err(error) = done {
        take_back(&mut into, &made);
        return Err(error.context("nothing was moved, and the SQLite tables are as they were"));
    }
    Ok(moved)
}

/// Fails when the database has a table of a source's name.
fn names_are_free(into: &mut Bulk, sources: &[Source]) -> anyhow::Result<()> {
    let sql = match into {
        Bulk::Mysql(_) => {
            "SELECT TABLE_NAME FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE()"
        }
        Bulk::Postgres(_) => {
            "SELECT c.relname::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = current_schema()"
        }
    };
    let there = into.texts(sql)?;
    let taken: Vec<&str> = sources
        .iter()
        .map(|source| source.table.name.as_str())
        .filter(|name| there.iter().any(|row| row[0].eq_ignore_ascii_case(name)))
        .collect();
    ensure!(
        taken.is_empty(),
        "the database already has these tables: {}. Nothing was moved; use an empty database, or remove them there first",
        taken.join(", ")
    );
    Ok(())
}

type Doing<'a> = (&'a mut Vec<String>, &'a mut Moved, &'a mut dyn FnMut(&str));

/// Makes, fills, ties together and checks every table.
fn carry(
    db: &Connection,
    into: &mut Bulk,
    sources: &[Source],
    (made, moved, say): Doing<'_>,
) -> anyhow::Result<()> {
    let kind = match into {
        Bulk::Mysql(_) => Kind::Mysql,
        Bulk::Postgres(_) => Kind::Postgres,
    };
    let mut sums = Vec::new();
    for source in sources {
        for sql in source.table.statements(kind) {
            into.execute(&sql)?;
        }
        made.push(source.table.name.clone());
        let sum = fill(db, into, source)?;
        say(&format!("{}: {} rows sent", source.table.name, sum.rows));
        moved.tables.push((source.table.name.clone(), sum.rows));
        sums.push(sum);
    }
    for source in sources {
        for sql in source.after(kind) {
            into.execute(&sql)?;
        }
    }
    for (source, sent) in sources.iter().zip(&sums) {
        let there = read_back(into, &source.table)?;
        ensure!(
            there == *sent,
            "the table {} did not arrive whole: {} rows were sent, {} are there{}",
            source.table.name,
            sent.rows,
            there.rows,
            if there.rows == sent.rows {
                ", with other values"
            } else {
                ""
            }
        );
    }
    say("every row was read back and compared");
    Ok(())
}

/// Removes the tables a failed move made, those that point at others first.
fn take_back(into: &mut Bulk, made: &[String]) {
    let mut left: Vec<String> = made.to_vec();
    // Each round removes those nothing points at any more.
    for _ in 0..made.len() {
        left.retain(|table| {
            into.execute(&format!("DROP TABLE {}", quoted(table)))
                .is_err()
        });
    }
    if !left.is_empty() {
        warn!(
            "server",
            "these tables of the failed move could not be removed again: {}",
            left.join(", ")
        );
    }
}

/// A table's rows, whatever their order: how many, and the sum of their hashes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Sum {
    rows: u64,
    hash: u128,
}

impl Sum {
    fn add(&mut self, table: &Table, row: &[Cell]) -> anyhow::Result<()> {
        let mut hasher = blake3::Hasher::new();
        for (cell, column) in row.iter().zip(&table.columns) {
            let bytes = canonical(cell, column.holds)
                .with_context(|| format!("{}.{}", table.name, column.name))?;
            match bytes {
                Some(bytes) => {
                    hasher.update(&(bytes.len() as u64).to_le_bytes());
                    hasher.update(&bytes);
                }
                None => {
                    hasher.update(&u64::MAX.to_le_bytes());
                }
            }
        }
        let mut half = [0; 16];
        half.copy_from_slice(&hasher.finalize().as_bytes()[..16]);
        self.rows += 1;
        self.hash = self.hash.wrapping_add(u128::from_le_bytes(half));
        Ok(())
    }
}

/// The same bytes for the same value, whichever database gave it; none for `NULL`.
fn canonical(cell: &Cell, holds: Holds) -> anyhow::Result<Option<Vec<u8>>> {
    let text = match cell {
        Cell::Null => return Ok(None),
        Cell::Text(text) => text.clone(),
        Cell::Bytes(bytes) => return Ok(Some(hex(bytes).into_bytes())),
        Cell::Integer(whole) => whole.to_string(),
        Cell::Unsigned(whole) => whole.to_string(),
        Cell::Real(number) => format!("{number:?}"),
        Cell::Single(number) => format!("{number:?}"),
        Cell::Date(_) | Cell::Time(_) => bail!("a time where none was sent"),
    };
    Ok(Some(match holds {
        Holds::Id | Holds::Integer | Holds::Boolean => text.parse::<i64>()?.to_le_bytes().to_vec(),
        Holds::Number => text.parse::<f64>()?.to_bits().to_le_bytes().to_vec(),
        // PostgreSQL writes bytes as \x00ff; MySQL's that happen to be text come as text.
        Holds::Bytes => match text.strip_prefix("\\x") {
            Some(digits) if matches!(cell, Cell::Text(_)) => digits.as_bytes().to_vec(),
            _ => hex(text.as_bytes()).into_bytes(),
        },
        Holds::Text | Holds::Time => text.into_bytes(),
    }))
}

/// Sends every row of a table.
fn fill(db: &Connection, into: &mut Bulk, source: &Source) -> anyhow::Result<Sum> {
    let table = &source.table;
    let names: Vec<String> = table
        .columns
        .iter()
        .map(|column| column.name.clone())
        .collect();
    let mut filling = Filling::new(&table.name, &names, false);
    let mut sum = Sum::default();
    let mut prepared = db.prepare(&source.select())?;
    let mut rows = prepared.query([])?;
    while let Some(row) = rows.next()? {
        let cells = table
            .columns
            .iter()
            .enumerate()
            .map(|(place, column)| cell(row.get_ref(place)?, column.holds))
            .collect::<anyhow::Result<Vec<_>>>()
            .with_context(|| format!("reading the table {}", table.name))?;
        sum.add(table, &cells)?;
        filling.push(into, cells)?;
    }
    filling.flush(into)?;
    Ok(sum)
}

/// SQLite's value as the column that holds it in the other database takes it.
fn cell(value: ValueRef<'_>, holds: Holds) -> anyhow::Result<Cell> {
    Ok(match (value, holds) {
        (ValueRef::Null, _) => Cell::Null,
        (ValueRef::Integer(whole), Holds::Number) => Cell::Real(whole as f64),
        (ValueRef::Integer(whole), Holds::Text) => Cell::Text(whole.to_string()),
        (ValueRef::Integer(whole), _) => Cell::Integer(whole),
        (ValueRef::Real(number), Holds::Text) => Cell::Text(number.to_string()),
        (ValueRef::Real(number), _) => Cell::Real(number),
        (ValueRef::Text(text), Holds::Bytes) => Cell::Bytes(text.to_vec()),
        (ValueRef::Text(text), _) => {
            let text = std::str::from_utf8(text).context("a text that is not UTF-8")?;
            Cell::Text(text.to_owned())
        }
        (ValueRef::Blob(bytes), _) => Cell::Bytes(bytes.to_vec()),
    })
}

/// The rows of a table as the other database has them.
fn read_back(from: &mut Bulk, table: &Table) -> anyhow::Result<Sum> {
    let as_text = matches!(from, Bulk::Postgres(_));
    let columns: Vec<String> = table
        .columns
        .iter()
        .map(|column| match as_text {
            true => format!("{}::text", quoted(&column.name)),
            false => quoted(&column.name),
        })
        .collect();
    let sql = format!("SELECT {} FROM {}", columns.join(", "), quoted(&table.name));
    let mut sum = Sum::default();
    from.scan(&sql, &mut |row| sum.add(table, &row))?;
    Ok(sum)
}

#[cfg(test)]
mod real_tests;
#[cfg(test)]
mod tests;
