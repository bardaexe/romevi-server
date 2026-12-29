// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A connection to the resources' SQLite file (`db/framework.sqlite`).

use super::{
    Fault, Job, Link, NoLink, Rows, Statement, Value, Wants, tables::Table, text, unsupported,
};
use crate::store::scripts;
use rusqlite::{
    Connection, ErrorCode, params_from_iter,
    types::{ToSqlOutput, ValueRef},
};
use serde_json::{Value as Json, json};
use std::{
    path::Path,
    time::{Duration, Instant},
};

/// How many virtual-machine steps pass between two looks at the clock.
const STEPS: i32 = 1000;

pub(super) struct Sqlite(Connection);

impl From<rusqlite::Error> for Fault {
    fn from(error: rusqlite::Error) -> Self {
        match error.sqlite_error_code() {
            // The progress handler's stop ([`Sqlite::run`], which says after how long).
            Some(ErrorCode::OperationInterrupted) => Self::Late(String::new()),
            _ => Self::Refused(error.to_string()),
        }
    }
}

impl rusqlite::ToSql for Value {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::Borrowed(match self {
            Self::Null => ValueRef::Null,
            Self::Integer(whole) => ValueRef::Integer(*whole),
            Self::Real(number) => ValueRef::Real(*number),
            Self::Text(text) => ValueRef::Text(text.as_bytes()),
        }))
    }
}

impl Sqlite {
    pub(super) fn open(path: &Path) -> Result<Self, NoLink> {
        scripts::connection(path).map(Self).map_err(|error| NoLink {
            why: format!("{}: {error}", path.display()),
            lasting: false,
        })
    }
}

impl Link for Sqlite {
    fn run(&mut self, job: &Job, limit: Duration) -> Result<Json, Fault> {
        let until = Instant::now() + limit;
        // Past it, SQLite interrupts the statement.
        self.0
            .progress_handler(STEPS, Some(move || Instant::now() >= until))?;
        let done = match job {
            Job::One(wants, statement) => one(&self.0, *wants, statement),
            Job::Together(statements) => together(&mut self.0, statements),
            Job::Columns(name) => columns(&self.0, name),
            Job::Create(table) => create(&mut self.0, table),
        };
        done.map_err(|fault| match fault {
            // SQLite undoes a stopped statement: the connection goes on.
            Fault::Late(_) => Fault::Refused(Fault::late(limit).message().to_owned()),
            fault => fault,
        })
    }

    fn answers(&mut self) -> bool {
        true
    }

    fn version(&self) -> String {
        format!("SQLite {}", rusqlite::version())
    }
}

/// The values for `sql`'s placeholders.
fn fitted(db: &Connection, statement: &Statement) -> Result<Vec<Value>, Fault> {
    let placeholders = db.prepare(&statement.sql)?.parameter_count();
    statement.fitted(placeholders)
}

/// Runs a statement to its end, whatever it returns.
fn run(db: &Connection, statement: &Statement) -> Result<(), Fault> {
    let values = fitted(db, statement)?;
    let mut prepared = db.prepare(&statement.sql)?;
    let mut rows = prepared.query(params_from_iter(values))?;
    while rows.next()?.is_some() {}
    Ok(())
}

fn one(db: &Connection, wants: Wants, statement: &Statement) -> Result<Json, Fault> {
    match wants {
        Wants::Rows => Ok(rows(db, statement, false)?.done()),
        Wants::First => Ok(rows(db, statement, true)?.first()),
        Wants::Id => {
            run(db, statement)?;
            Ok(json!(db.last_insert_rowid()))
        }
        Wants::Changed => {
            // What this statement changed: SQLite's own count is the last insert, update or
            // delete's, which a statement that makes a table leaves as it was.
            let before = db.total_changes();
            run(db, statement)?;
            Ok(json!(db.total_changes() - before))
        }
    }
}

/// The rows a statement gives, or its first alone.
fn rows(db: &Connection, statement: &Statement, first: bool) -> Result<Rows, Fault> {
    let values = fitted(db, statement)?;
    let mut prepared = db.prepare(&statement.sql)?;
    let names: Vec<String> = prepared
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mut answer = Rows::of(names);
    let mut rows = prepared.query(params_from_iter(values))?;
    while let Some(row) = rows.next()? {
        let columns = (0..answer.names.len())
            .map(|index| value(row.get_ref(index)?, &answer.names[index]))
            .collect::<Result<Vec<_>, Fault>>()?;
        answer.push(columns)?;
        if first {
            break;
        }
    }
    Ok(answer)
}

fn value(value: ValueRef<'_>, column: &str) -> Result<Json, Fault> {
    Ok(match value {
        ValueRef::Null => Json::Null,
        ValueRef::Integer(whole) => json!(whole),
        ValueRef::Real(number) => json!(number),
        ValueRef::Text(text) => {
            let text = std::str::from_utf8(text).map_err(|_| unsupported(column, "no text"))?;
            json!(text)
        }
        ValueRef::Blob(_) => return Err(unsupported(column, "a blob")),
    })
}

fn together(db: &mut Connection, statements: &[Statement]) -> Result<Json, Fault> {
    let transaction = db.transaction()?;
    for statement in statements {
        run(&transaction, statement)?;
    }
    transaction.commit()?;
    Ok(Json::Bool(true))
}

fn create(db: &mut Connection, table: &Table) -> Result<Json, Fault> {
    if db.table_exists(None, table.name.as_str())? {
        return Ok(Json::Bool(false));
    }
    let statements: Vec<Statement> = table
        .statements(super::Kind::Sqlite)
        .into_iter()
        .map(|sql| Statement::new(sql, Vec::new()))
        .collect();
    together(db, &statements)
}

/// The columns of the table `name`, in their order, each `{name, type, notNull, primaryKey}`
/// (`type` left out when the column declares none); null when there is no such table (a view
/// is not one). Read from the schema, not with a pragma, which scripts still cannot run.
fn columns(db: &Connection, name: &str) -> Result<Json, Fault> {
    if !db.table_exists(None, name)? {
        return Ok(Json::Null);
    }
    // Prepared, never run: only the names of its columns are wanted.
    let select = format!("SELECT * FROM {}", text::quoted(name));
    let names: Vec<String> = db
        .prepare(&select)?
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mut list = Vec::with_capacity(names.len());
    for column in &names {
        let (declared, _collation, not_null, primary_key, _counts_up) =
            db.column_metadata(None, name, column.as_str())?;
        let mut entry = json!({
            "name": column,
            "notNull": not_null,
            "primaryKey": primary_key,
        });
        let declared = declared.and_then(|text| text.to_str().ok());
        if let Some(declared) = declared.filter(|text| !text.is_empty()) {
            entry["type"] = json!(declared);
        }
        list.push(entry);
    }
    Ok(Json::Array(list))
}
