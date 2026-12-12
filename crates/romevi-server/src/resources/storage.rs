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

#[cfg(test)]
pub(super) fn install(runtime: &mut Runtime, db: Arc<Mutex<Connection>>) {
    install_with_world(runtime, db, None)
}
pub(super) fn install_with_world(
    runtime: &mut Runtime,
    db: Arc<Mutex<Connection>>,
    server: Option<std::sync::Weak<crate::Shared>>,
) {
    runtime.configure(move |name, lua| {
        super::population::install(lua,name,server.clone())?;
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
