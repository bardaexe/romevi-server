// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_script::{
    Runtime,
    mlua::{self, LuaSerdeExt, Value},
};
use rusqlite::{params_from_iter, types::Value as SqlValue, Connection}; // B-f stub
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
pub(super) fn open(path: &Path) -> anyhow::Result<Arc<Mutex<Connection>>> { todo!("B-f §3.1 open") }
pub(super) fn install(runtime: &mut Runtime, db: Arc<Mutex<Connection>>, world: Option<std::sync::Weak<crate::Shared>>) { todo!("B-f §3.2 install") }
fn locked(db: &Mutex<Connection>) -> mlua::Result<std::sync::MutexGuard<'_, Connection>> { todo!("B-f §3.3 locked") }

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

fn to_lua(lua: &mlua::Lua, value: &serde_json::Value) -> mlua::Result<Value> { todo!("B-f §3.4 to_lua") }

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

fn parameter(lua: &mlua::Lua, value: Value) -> mlua::Result<SqlValue> { todo!("B-f §3.5 parameter") }
fn query(db: &Connection, statement: (&str, &[SqlValue]), operation: &str) -> anyhow::Result<serde_json::Value> { todo!("B-f §3.6 query") }
fn deadline(db: &Connection) -> rusqlite::Result<()> { todo!("B-f §3.7 deadline") }

#[cfg(test)]
mod tests;
