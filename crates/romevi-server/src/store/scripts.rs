// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resources' database: opened with its limits, and one statement run within its deadline.
use rusqlite::{
    Connection,
    hooks::{AuthAction, AuthContext, Authorization},
    limits::Limit,
    params_from_iter,
    types::{Value as SqlValue, ValueRef},
};
use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// How long a busy database is waited for.
const BUSY: Duration = Duration::from_secs(2);
/// The largest string or blob a resource stores.
const MAX_LENGTH: i32 = 1_048_576;
/// The longest SQL of one statement.
const MAX_SQL: i32 = 65_536;
/// The most rows one query returns.
const MAX_ROWS: usize = 4096;
/// How long a statement (or a transaction's statements together) may run.
const TIME: Duration = Duration::from_millis(100);
/// How many virtual-machine steps pass between two looks at the clock.
const STEPS: i32 = 1000;

/// Opens (or makes) the resources' database at `path`, shared.
pub(crate) fn open(path: &Path) -> anyhow::Result<Arc<Mutex<Connection>>> {
    let db = Connection::open(path)?;
    db.busy_timeout(BUSY)?;
    // Answers with the mode it took.
    db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    db.pragma_update(None, "foreign_keys", true)?;
    // The format existing databases have.
    db.execute(
        "CREATE TABLE IF NOT EXISTS resource_kvp (resource TEXT NOT NULL, key TEXT NOT NULL, \
         value TEXT NOT NULL, PRIMARY KEY(resource,key))",
        [],
    )?;
    db.set_limit(Limit::SQLITE_LIMIT_LENGTH, MAX_LENGTH)?;
    db.set_limit(Limit::SQLITE_LIMIT_SQL_LENGTH, MAX_SQL)?;
    // Scripts reach no other file, no setting of the connection and no native code.
    db.authorizer(Some(|context: AuthContext<'_>| match context.action {
        AuthAction::Attach { .. }
        | AuthAction::Detach { .. }
        | AuthAction::Pragma { .. }
        // A parameterised ATTACH comes without a file name, as an action the binding does not
        // know.
        | AuthAction::Unknown { .. } => Authorization::Deny,
        AuthAction::Function { function_name }
            if function_name.eq_ignore_ascii_case("load_extension") =>
        {
            Authorization::Deny
        }
        _ => Authorization::Allow,
    }))?;
    Ok(Arc::new(Mutex::new(db)))
}

/// Run a statement to its end, whatever it returns.
pub(crate) fn run(db: &Connection, sql: &str, values: &[SqlValue]) -> rusqlite::Result<()> {
    let mut stmt = db.prepare(sql)?;
    let mut rows = stmt.query(params_from_iter(values))?;
    while rows.next()?.is_some() {}
    Ok(())
}

/// One statement of `Database`: `query` its rows, `scalar` the first column of its first row,
/// `insert` the new row's id, `execute` how many rows it changed.
pub(crate) fn statement(
    db: &Connection,
    sql: &str,
    values: &[SqlValue],
    operation: &str,
) -> anyhow::Result<serde_json::Value> {
    deadline(db)?;
    match operation {
        "insert" => {
            run(db, sql, values)?;
            Ok(serde_json::json!(db.last_insert_rowid()))
        }
        "execute" => {
            // What this statement changed: SQLite's own count is the last insert, update or
            // delete's, which a statement that makes a table leaves as it was.
            let before = db.total_changes();
            run(db, sql, values)?;
            Ok(serde_json::json!(db.total_changes() - before))
        }
        "scalar" if db.prepare(sql)?.column_count() == 0 => {
            run(db, sql, values)?;
            Ok(serde_json::Value::Null)
        }
        "scalar" => query(db, (sql, values), "scalar"),
        _ => {
            let rows = query(db, (sql, values), "query")?;
            // A statement that returns no columns has no rows either.
            Ok(if rows.is_array() {
                rows
            } else {
                serde_json::json!([])
            })
        }
    }
}

/// Run one statement within its deadline: its rows as objects by column name (`scalar`: the
/// first column of the first row), or for a statement without result columns, the new row's
/// id (`insert`) or how many rows it changed.
pub(crate) fn query(
    db: &Connection,
    statement: (&str, &[SqlValue]),
    operation: &str,
) -> anyhow::Result<serde_json::Value> {
    let (sql, values) = statement;
    deadline(db)?;
    let mut stmt = db.prepare(sql)?;
    if stmt.column_count() == 0 {
        let before = db.total_changes();
        let mut rows = stmt.query(params_from_iter(values))?;
        while rows.next()?.is_some() {}
        return Ok(if operation == "insert" {
            serde_json::json!(db.last_insert_rowid())
        } else {
            serde_json::json!(db.total_changes() - before)
        });
    }
    let names: Vec<String> = stmt.column_names().into_iter().map(str::to_owned).collect();
    let mut rows = stmt.query(params_from_iter(values))?;
    let mut list = Vec::new();
    while let Some(row) = rows.next()? {
        if list.len() == MAX_ROWS {
            anyhow::bail!("SQL row limit");
        }
        let mut columns = Vec::with_capacity(names.len());
        for index in 0..names.len() {
            columns.push(match row.get_ref(index)? {
                ValueRef::Null => serde_json::Value::Null,
                ValueRef::Integer(whole) => serde_json::json!(whole),
                ValueRef::Real(number) => serde_json::json!(number),
                ValueRef::Text(text) => {
                    serde_json::Value::String(std::str::from_utf8(text)?.to_owned())
                }
                ValueRef::Blob(_) => anyhow::bail!("SQL blobs are unsupported"),
            });
        }
        if operation == "scalar" {
            return Ok(columns.swap_remove(0));
        }
        list.push(serde_json::Value::Object(
            names.iter().cloned().zip(columns).collect(),
        ));
    }
    Ok(if operation == "scalar" {
        serde_json::Value::Null
    } else {
        serde_json::Value::Array(list)
    })
}

/// The connection's next work gets [`TIME`]: past it, SQLite interrupts it.
pub(crate) fn deadline(db: &Connection) -> rusqlite::Result<()> {
    let until = Instant::now() + TIME;
    db.progress_handler(STEPS, Some(move || Instant::now() >= until))
}
