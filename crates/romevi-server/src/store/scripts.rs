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
    sync::{Arc, Mutex, Weak},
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
/// How often the write-ahead log is copied into the database.
const COPY_EVERY: Duration = Duration::from_secs(60);
/// How often the thread that copies looks whether the database is still open.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// How many virtual-machine steps pass between two looks at the clock.
const STEPS: i32 = 1000;

/// Opens (or makes) the resources' database at `path`, shared.
///
/// A script's statement does not wait for the disk to confirm it: the change is with the
/// operating system when it returns, and on the disk with the next copy into the database, which
/// a thread of its own makes ([`copy_behind`]). A server that crashes loses nothing of it; a PC
/// that loses power may lose the changes since the last copy, and the database stays whole.
pub(crate) fn open(path: &Path) -> anyhow::Result<Arc<Mutex<Connection>>> {
    let db = Connection::open(path)?;
    db.busy_timeout(BUSY)?;
    // Answers with the mode it took.
    db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    db.pragma_update(None, "synchronous", "NORMAL")?;
    // Answers with the number of pages it took.
    db.query_row("PRAGMA wal_autocheckpoint = 0", [], |_| Ok(()))?;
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
    let db = Arc::new(Mutex::new(db));
    let (path, held) = (path.to_owned(), Arc::downgrade(&db));
    std::thread::Builder::new()
        .name("romevi-database".into())
        .spawn(move || copy_behind(&path, &held))?;
    Ok(db)
}

/// Copies the write-ahead log into the database at `path` every [`COPY_EVERY`], on a connection
/// of its own that holds up no statement, for as long as the database is open.
fn copy_behind(path: &Path, held: &Weak<Mutex<Connection>>) {
    let mut copied = Instant::now();
    let mut failed = false;
    loop {
        std::thread::sleep(LOOK_EVERY);
        if held.strong_count() == 0 {
            return;
        }
        if copied.elapsed() < COPY_EVERY {
            continue;
        }
        copied = Instant::now();
        match copy(path) {
            Ok(()) => failed = false,
            Err(error) if !std::mem::replace(&mut failed, true) => warn!(
                "server",
                "the resources' database could not be brought up to date and is tried again: {error}"
            ),
            Err(_) => {}
        }
    }
}

/// Copies what it can of the write-ahead log into the database at `path`, waiting for nobody.
fn copy(path: &Path) -> rusqlite::Result<()> {
    let db = Connection::open(path)?;
    db.query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |_| Ok(()))
}

/// `values`, then `NULL` for each of `sql`'s placeholders past the last of them: a list written
/// in a script loses the nils at its end (Lua keeps none there), so what it leaves out is nil.
/// More values than placeholders stay as they are, for the statement to refuse.
pub(crate) fn filled(
    db: &Connection,
    sql: &str,
    mut values: Vec<SqlValue>,
) -> rusqlite::Result<Vec<SqlValue>> {
    let placeholders = db.prepare(sql)?.parameter_count();
    if values.len() < placeholders {
        values.resize(placeholders, SqlValue::Null);
    }
    Ok(values)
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

/// The columns of the table `name`, in their order, each `{name, type, notNull, primaryKey}`
/// (`type` left out when the column declares none); `None` when there is no such table (a view
/// is not one). Read from the schema, not with a pragma, which scripts still cannot run.
pub(crate) fn columns(db: &Connection, name: &str) -> anyhow::Result<Option<serde_json::Value>> {
    if !db.table_exists(None, name)? {
        return Ok(None);
    }
    // Prepared, never run: only the names of its columns are wanted.
    let select = format!("SELECT * FROM \"{}\"", name.replace('"', "\"\""));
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
        let mut entry = serde_json::json!({
            "name": column,
            "notNull": not_null,
            "primaryKey": primary_key,
        });
        let declared = declared.and_then(|text| text.to_str().ok());
        if let Some(declared) = declared.filter(|text| !text.is_empty()) {
            entry["type"] = serde_json::Value::String(declared.to_owned());
        }
        list.push(entry);
    }
    Ok(Some(serde_json::Value::Array(list)))
}

/// The connection's next work gets [`TIME`]: past it, SQLite interrupts it.
pub(crate) fn deadline(db: &Connection) -> rusqlite::Result<()> {
    let until = Instant::now() + TIME;
    db.progress_handler(STEPS, Some(move || Instant::now() >= until))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::world_file::TestWorld;

    #[test]
    fn statements_wait_for_no_disk_and_the_copy_brings_the_database_up_to_date() {
        let file = TestWorld::new("scripts");
        let db = open(&file.0).unwrap();
        let held = db.lock().unwrap();
        let before = std::fs::metadata(&file.0).unwrap().len();
        run(&held, "CREATE TABLE things (n INTEGER)", &[]).unwrap();
        run(&held, "INSERT INTO things VALUES (7)", &[]).unwrap();
        assert_eq!(std::fs::metadata(&file.0).unwrap().len(), before);
        copy(&file.0).unwrap();
        assert!(std::fs::metadata(&file.0).unwrap().len() > before);
    }
}
