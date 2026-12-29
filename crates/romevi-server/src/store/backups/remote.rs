// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The tables of a MySQL, MariaDB or PostgreSQL database in a backup, read and written through
//! the server's own connection: no other program is needed. All tables are read in one
//! transaction that sees one moment, while the scripts go on.
//!
//! `database/dump.json` holds the statements that make everything again and names each table's
//! rows, an entry with one JSON array a line.

use super::archive::{Archive, Writing};
use crate::store::database::{
    Kind, Options,
    bulk::{Bulk, Cell, Filling},
};
use anyhow::{Context, ensure};
use serde::{Deserialize, Serialize};
use std::io::Write;

mod mysql;
mod postgres;

const DUMP: &str = "database/dump.json";

/// A table's rows in a backup.
#[derive(Debug, Serialize, Deserialize)]
struct Table {
    name: String,
    columns: Vec<String>,
    /// PostgreSQL: it has a column that always counts by itself, and takes the values kept.
    overriding: bool,
    entry: String,
    rows: u64,
}

/// A database's tables in a backup.
#[derive(Debug, Serialize, Deserialize)]
struct Dump {
    kind: Kind,
    /// Removes the tables of the same names, and makes them empty.
    before: Vec<String>,
    tables: Vec<Table>,
    /// What comes once the rows are there: indexes, keys to other tables, triggers, views.
    after: Vec<String>,
}

/// What a database holds, before its rows are read.
struct Plan {
    before: Vec<String>,
    /// Each table with its columns, whether they are overridden, and the query for its rows.
    tables: Vec<(String, Vec<String>, bool, String)>,
    after: Vec<String>,
}

/// Puts the tables of the database `options` describe into `out`: how many tables and rows.
/// `left_out` hears of what is in the database and not in the backup.
pub(super) fn save(
    options: &Options,
    out: &mut Writing,
    left_out: &mut Vec<String>,
) -> anyhow::Result<(u64, u64)> {
    let mut from = Bulk::connect(options)?;
    let plan = match options.kind {
        Kind::Postgres => postgres::plan(&mut from, left_out)?,
        _ => mysql::plan(&mut from, left_out)?,
    };
    let mut dump = Dump {
        kind: options.kind,
        before: plan.before,
        tables: Vec::new(),
        after: plan.after,
    };
    let mut all = 0;
    for (name, columns, overriding, sql) in plan.tables {
        let entry = format!("database/{}.jsonl", dump.tables.len() + 1);
        let mut rows = 0;
        out.entry(&entry, |out| {
            from.scan(&sql, &mut |row| {
                rows += 1;
                let row: Vec<_> = row.iter().map(Cell::written).collect();
                serde_json::to_writer(&mut *out, &row)?;
                out.write_all(b"\n")?;
                Ok(())
            })
        })?;
        all += rows;
        dump.tables.push(Table {
            name,
            columns,
            overriding,
            entry,
            rows,
        });
    }
    from.execute("COMMIT")?;
    out.entry(DUMP, |out| Ok(serde_json::to_writer(out, &dump)?))?;
    Ok((dump.tables.len() as u64, all))
}

/// Whether the backup holds the tables of such a database.
pub(super) fn is_in(archive: &Archive) -> bool {
    archive.names().any(|name| name == DUMP)
}

/// Puts the tables of the backup `from` in the place of those of the same names. PostgreSQL does
/// all of it or nothing; with MySQL and MariaDB an error may leave a part done.
pub(super) fn restore(options: &Options, from: &mut Archive) -> anyhow::Result<()> {
    let dump: Dump = serde_json::from_slice(&from.read(DUMP)?).context(DUMP)?;
    ensure!(
        dump.kind == options.kind,
        "the backup is of a {} database, and the settings name a {} one",
        dump.kind.word(),
        options.kind.word()
    );
    let mut into = Bulk::connect(options)?;
    let begin: &[&str] = match options.kind {
        Kind::Postgres => &["BEGIN"],
        _ => mysql::BEGIN,
    };
    for sql in begin {
        into.execute(sql)?;
    }
    for sql in &dump.before {
        into.execute(sql)?;
    }
    for table in &dump.tables {
        fill(&mut into, from, table)?;
    }
    for sql in &dump.after {
        into.execute(sql)?;
    }
    if options.kind == Kind::Postgres {
        into.execute("COMMIT")?;
    }
    Ok(())
}

fn fill(into: &mut Bulk, from: &mut Archive, table: &Table) -> anyhow::Result<()> {
    // A table whose every column is computed has rows and nothing to say of them.
    if table.columns.is_empty() {
        return Ok(());
    }
    let mut filling = Filling::new(&table.name, &table.columns, table.overriding);
    let mut rows = 0;
    from.lines(&table.entry, |line| {
        let row: Vec<serde_json::Value> = serde_json::from_str(line)?;
        let row = row.into_iter().map(Cell::read);
        rows += 1;
        filling.push(into, row.collect::<anyhow::Result<_>>()?)
    })
    .with_context(|| format!("the rows of {}", table.name))?;
    filling.flush(into)?;
    ensure!(
        rows == table.rows,
        "the backup has {rows} rows of {} and should have {}",
        table.name,
        table.rows
    );
    Ok(())
}
