// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_script::{
    Runtime,
    mlua::{self, LuaSerdeExt, Value},
};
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
pub(super) fn open(path: &Path) -> anyhow::Result<Arc<Mutex<Connection>>> {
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

/// Configures every resource the runtime starts: with a server, the entity classes' and the
/// routing buckets' primitives; always the storage and database primitives.
pub(super) fn install(
    runtime: &mut Runtime,
    db: Arc<Mutex<Connection>>,
    world: Option<std::sync::Weak<crate::app::Hub>>,
) {
    runtime.configure(move |name, lua| {
        if let Some(world) = &world {
            super::entity_api::install(name, lua, world)?;
            super::buckets::primitives(lua, world)?;
        }
        primitives(name, lua, &db)
    });
}

/// The database, locked for one piece of work. A deadline left by earlier work is cleared:
/// only work that sets its own ([`deadline`]) is timed.
fn locked(db: &Mutex<Connection>) -> mlua::Result<std::sync::MutexGuard<'_, Connection>> {
    let guard = db
        .lock()
        .map_err(|error| mlua::Error::runtime(error.to_string()))?;
    guard
        .progress_handler(0, None::<fn() -> bool>)
        .map_err(mlua::Error::external)?;
    Ok(guard)
}

/// The primitives of the `Storage` and `Database` groups (`romevi-script/src/api/storage.lua`
/// and `database.lua`). The groups check their arguments; an SQL error is handed back as text.
fn primitives(owner: &str, lua: &mlua::Lua, db: &Arc<Mutex<Connection>>) -> mlua::Result<()> {
    let p = romevi_script::primitives(lua)?;
    let (kept, resource) = (Arc::clone(db), owner.to_owned());
    p.set(
        "storageGet",
        lua.create_function(move |_, key: String| {
            use rusqlite::OptionalExtension;
            locked(&kept)?
                .query_row(
                    "SELECT value FROM resource_kvp WHERE resource=?1 AND key=?2",
                    [&resource, &key],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(mlua::Error::external)
        })?,
    )?;
    let (kept, resource) = (Arc::clone(db), owner.to_owned());
    p.set(
        "storageSet",
        lua.create_function(move |_, (key, value): (String, Option<String>)| {
            let db = locked(&kept)?;
            match value {
                Some(value) => db.execute(
                    "INSERT INTO resource_kvp VALUES (?1,?2,?3) ON CONFLICT(resource,key) DO UPDATE SET value=excluded.value",
                    [&resource, &key, &value],
                ),
                None => db.execute(
                    "DELETE FROM resource_kvp WHERE resource=?1 AND key=?2",
                    [&resource, &key],
                ),
            }
            .map_err(mlua::Error::external)?;
            Ok(())
        })?,
    )?;
    let kept = Arc::clone(db);
    p.set(
        "sql",
        lua.create_function(
            move |lua, (operation, sql, params): (String, String, mlua::Table)| {
                let values = values(lua, &params)?;
                let result = {
                    let db = locked(&kept)?;
                    statement(&db, &sql, &values, &operation)
                };
                match result {
                    Ok(value) => Ok((true, to_lua(lua, &value)?)),
                    Err(why) => Ok((false, Value::String(lua.create_string(why.to_string())?))),
                }
            },
        )?,
    )?;
    let kept = Arc::clone(db);
    p.set(
        "sqlTransaction",
        lua.create_function(move |lua, statements: mlua::Table| {
            let list = statements
                .sequence_values::<mlua::Table>()
                .map(|statement| {
                    let statement = statement?;
                    Ok((
                        statement.get::<String>("sql")?,
                        values(lua, &statement.get::<mlua::Table>("params")?)?,
                    ))
                })
                .collect::<mlua::Result<Vec<_>>>()?;
            let mut db = locked(&kept)?;
            let done = (|| -> anyhow::Result<()> {
                deadline(&db)?;
                let tx = db.transaction()?;
                for (sql, values) in &list {
                    run(&tx, sql, values)?;
                }
                tx.commit()?;
                Ok(())
            })();
            Ok(match done {
                Ok(()) => (true, None),
                Err(why) => (false, Some(why.to_string())),
            })
        })?,
    )
}

/// A list of placeholder values as `database.lua` hands it over: `n` of them, holes nil.
fn values(lua: &mlua::Lua, params: &mlua::Table) -> mlua::Result<Vec<SqlValue>> {
    let n: Option<usize> = params.get("n")?;
    (1..=n.unwrap_or(0))
        .map(|index| parameter(lua, params.raw_get(index)?))
        .collect()
}

/// A JSON value for a script: `null` is `nil` (a missing column reads as `nil`).
fn to_lua(lua: &mlua::Lua, value: &serde_json::Value) -> mlua::Result<Value> {
    lua.to_value_with(
        value,
        mlua::SerializeOptions::new()
            .serialize_none_to_null(false)
            .serialize_unit_to_null(false),
    )
}

/// Run a statement to its end, whatever it returns.
fn run(db: &Connection, sql: &str, values: &[SqlValue]) -> rusqlite::Result<()> {
    let mut stmt = db.prepare(sql)?;
    let mut rows = stmt.query(params_from_iter(values))?;
    while rows.next()?.is_some() {}
    Ok(())
}

/// One statement of `Database`: `query` its rows, `scalar` the first column of its first row,
/// `insert` the new row's id, `execute` how many rows it changed.
fn statement(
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

/// One `?` placeholder's value from a script.
fn parameter(lua: &mlua::Lua, value: Value) -> mlua::Result<SqlValue> {
    Ok(match value {
        Value::Nil => SqlValue::Null,
        Value::Boolean(yes) => SqlValue::Integer(i64::from(yes)),
        Value::Integer(whole) => SqlValue::Integer(whole),
        Value::Number(number) => SqlValue::Real(number),
        Value::String(text) => SqlValue::Text(text.to_str()?.to_owned()),
        other => {
            let json: serde_json::Value = lua.from_value(other)?;
            return Err(mlua::Error::runtime(format!(
                "unsupported SQL parameter: {json}"
            )));
        }
    })
}

/// Run one statement within its deadline: its rows as objects by column name (`scalar`: the
/// first column of the first row), or for a statement without result columns, the new row's
/// id (`insert`) or how many rows it changed.
fn query(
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
fn deadline(db: &Connection) -> rusqlite::Result<()> {
    let until = Instant::now() + TIME;
    db.progress_handler(STEPS, Some(move || Instant::now() >= until))
}

#[cfg(test)]
mod tests;
