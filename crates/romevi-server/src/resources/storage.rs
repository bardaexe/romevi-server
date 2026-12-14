use romevi_script::{
    Runtime,
    mlua::{self, Function, LuaSerdeExt, Value},
};
use rusqlite::{Connection, params_from_iter, types::Value as SqlValue};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

pub(super) fn open(path: &Path) -> anyhow::Result<Arc<Mutex<Connection>>> {
    let db = Connection::open(path)?;
    db.busy_timeout(std::time::Duration::from_secs(2))?;
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; CREATE TABLE IF NOT EXISTS resource_kvp (resource TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY(resource,key));")?;
    db.set_limit(rusqlite::limits::Limit::SQLITE_LIMIT_LENGTH, 1024 * 1024)?;
    db.set_limit(rusqlite::limits::Limit::SQLITE_LIMIT_SQL_LENGTH, 65536)?;
    db.authorizer(Some(|ctx: rusqlite::hooks::AuthContext<'_>| {
        use rusqlite::hooks::{AuthAction, Authorization};
        match ctx.action {
            // SQLite supplies no filename while preparing parameterized ATTACH;
            // rusqlite represents that authorization action as Unknown.
            AuthAction::Unknown { .. }
            | AuthAction::Attach { .. }
            | AuthAction::Detach { .. }
            | AuthAction::Pragma { .. } => Authorization::Deny,
            AuthAction::Function { function_name }
                if function_name.eq_ignore_ascii_case("load_extension") =>
            {
                Authorization::Deny
            }
            _ => Authorization::Allow,
        }
    }))?;
    Ok(Arc::new(Mutex::new(db)))
}

/// Install storage (KVP, MySQL) in every resource, and, with a server, its entity API.
pub(super) fn install(
    runtime: &mut Runtime,
    db: Arc<Mutex<Connection>>,
    world: Option<std::sync::Weak<crate::Shared>>,
) {
    runtime.configure(move |name, lua| {
        if let Some(world) = &world {
            super::vehicles::install(name, lua, world)?;
            super::buckets::primitives(lua, world)?;
        }
        primitives(name, lua, &db)?;
        lua.globals().set("GetGameMode", lua.create_function(|_, ()| Ok(romevi_session::MODE))?)?;
        let owner = name.to_owned();
        let kvp = Arc::clone(&db);
        lua.globals().set("SetResourceKvp", lua.create_function(move |_, (key, value): (String, String)| {
            if key.len() > 128 || value.len() > 65536 { return Err(mlua::Error::runtime("KVP size limit")); }
            kvp.lock().map_err(|error| mlua::Error::runtime(error.to_string()))?.execute("INSERT INTO resource_kvp VALUES (?1,?2,?3) ON CONFLICT(resource,key) DO UPDATE SET value=excluded.value", [&owner, &key, &value]).map_err(mlua::Error::external)?;
            Ok(())
        })?)?;
        let owner = name.to_owned();
        let kvp = Arc::clone(&db);
        lua.globals().set("GetResourceKvp", lua.create_function(move |_, key: String| {
            use rusqlite::OptionalExtension;
            kvp.lock().map_err(|error| mlua::Error::runtime(error.to_string()))?.query_row("SELECT value FROM resource_kvp WHERE resource=?1 AND key=?2", [&owner, &key], |row| row.get::<_, String>(0)).optional().map_err(mlua::Error::external)
        })?)?;
        let mysql = lua.create_table()?;
        let transactions = Arc::clone(&db);
        mysql.set("transaction", lua.create_function(move |lua, statements: mlua::Table| {
            let mut db = transactions.lock().map_err(|error| mlua::Error::runtime(error.to_string()))?;
            deadline(&db).map_err(mlua::Error::external)?;
            let tx = db.transaction().map_err(mlua::Error::external)?;
            if statements.raw_len() > 64 { return Err(mlua::Error::runtime("transaction statement limit")); }
            for statement in statements.sequence_values::<mlua::Table>() {
                let statement = statement?;
                let sql: String = statement.get("query")?;
                if sql.len() > 65536 { return Err(mlua::Error::runtime("SQL length limit")); }
                let values: mlua::Table = statement.get("values")?;
                let values = values.sequence_values::<Value>().map(|v| parameter(lua, v?)).collect::<mlua::Result<Vec<_>>>()?;
                tx.execute(&sql, params_from_iter(values)).map_err(mlua::Error::external)?;
            }
            tx.commit().map_err(mlua::Error::external)?;
            Ok(true)
        })?)?;
        for operation in ["query", "insert", "scalar", "update"] {
            let db = Arc::clone(&db);
            let function = lua.create_function(move |lua, (sql, params, callback): (String, Option<mlua::Table>, Option<Function>)| {
                if sql.len() > 65536 { return Err(mlua::Error::runtime("SQL length limit")); }
                let params = params.map(|table| table.sequence_values::<Value>().map(|v| parameter(lua, v?)).collect::<mlua::Result<Vec<_>>>()).transpose()?.unwrap_or_default();
                let value = {
                    let db = db.lock().map_err(|error| mlua::Error::runtime(error.to_string()))?;
                    query(&db, (&sql, &params), operation).map_err(mlua::Error::external)?
                };
                let result = lua.to_value_with(&value, mlua::SerializeOptions::new().serialize_none_to_null(false).serialize_unit_to_null(false))?;
                if let Some(callback) = callback { callback.call::<()>(result.clone())?; }
                Ok(result)
            })?;
            let callable = lua.create_table()?;
            callable.set("await", function.clone())?;
            let meta = lua.create_table()?;
            meta.set("__call", lua.create_function(move |_, (_table, args): (mlua::Table, mlua::MultiValue)| function.call::<Value>(args))?)?;
            callable.set_metatable(Some(meta))?;
            mysql.set(operation, callable)?;
        }
        lua.globals().set("MySQL", mysql)
    })
}

fn locked(db: &Mutex<Connection>) -> mlua::Result<std::sync::MutexGuard<'_, Connection>> {
    db.lock()
        .map_err(|error| mlua::Error::runtime(error.to_string()))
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

fn parameter(lua: &mlua::Lua, value: Value) -> mlua::Result<SqlValue> {
    match value {
        Value::Nil => Ok(SqlValue::Null),
        Value::Boolean(v) => Ok(SqlValue::Integer(i64::from(v))),
        Value::Integer(v) => Ok(SqlValue::Integer(v)),
        Value::Number(v) => Ok(SqlValue::Real(v)),
        Value::String(v) => Ok(SqlValue::Text(v.to_str()?.to_owned())),
        _ => Err(mlua::Error::runtime(format!(
            "unsupported SQL parameter: {}",
            lua.from_value::<serde_json::Value>(value)?
        ))),
    }
}

fn query(
    db: &Connection,
    statement: (&str, &[SqlValue]),
    operation: &str,
) -> anyhow::Result<serde_json::Value> {
    use rusqlite::types::ValueRef;
    deadline(db)?;
    let mut stmt = db.prepare(statement.0)?;
    let params = params_from_iter(statement.1);
    if stmt.column_count() == 0 {
        let changes = stmt.execute(params)?;
        return Ok(match operation {
            "insert" => serde_json::json!(db.last_insert_rowid()),
            _ => serde_json::json!(changes),
        });
    }
    let columns = stmt
        .column_names()
        .iter()
        .map(|name| (*name).to_owned())
        .collect::<Vec<_>>();
    let mut rows = stmt.query(params)?;
    let mut output = Vec::new();
    while let Some(row) = rows.next()? {
        if output.len() >= 4096 {
            anyhow::bail!("SQL row limit");
        }
        let mut object = serde_json::Map::new();
        for (index, name) in columns.iter().enumerate() {
            let value = match row.get_ref(index)? {
                ValueRef::Null => serde_json::Value::Null,
                ValueRef::Integer(v) => serde_json::json!(v),
                ValueRef::Real(v) => serde_json::json!(v),
                ValueRef::Text(v) => serde_json::json!(std::str::from_utf8(v)?),
                ValueRef::Blob(_) => anyhow::bail!("SQL blobs are unsupported"),
            };
            if operation == "scalar" {
                return Ok(value);
            }
            object.insert(name.clone(), value);
        }
        output.push(serde_json::Value::Object(object));
    }
    Ok(if operation == "scalar" {
        serde_json::Value::Null
    } else {
        serde_json::Value::Array(output)
    })
}

fn deadline(db: &Connection) -> rusqlite::Result<()> {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(100);
    db.progress_handler(1000, Some(move || std::time::Instant::now() >= end))
}

#[cfg(test)]
mod tests;
