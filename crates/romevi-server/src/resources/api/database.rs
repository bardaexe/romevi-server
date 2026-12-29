// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Database` (`romevi-script/src/api/database.lua`): SQL on the resources'
//! database, one statement or a transaction, and a table's columns. The group checks its
//! arguments; an SQL error is handed back as text.

use super::storage::locked;
use crate::store::scripts::{columns, deadline, filled, run, statement};
use romevi_script::figures::database_call;
use romevi_script::mlua::{self, LuaSerdeExt, Value};
use rusqlite::{Connection, types::Value as SqlValue};
use std::sync::{Arc, Mutex};

/// Add `P.sql`, `P.sqlTransaction` and `P.sqlColumns` to a resource's primitives.
pub(in crate::resources) fn primitives(
    lua: &mlua::Lua,
    db: &Arc<Mutex<Connection>>,
) -> mlua::Result<()> {
    let table = romevi_script::primitives(lua)?;
    let kept = Arc::clone(db);
    table.set(
        "sql",
        lua.create_function(
            move |lua, (operation, sql, params): (String, String, mlua::Table)| {
                let values = values(lua, &params)?;
                let result = {
                    let _counted = database_call(lua);
                    let db = locked(&kept)?;
                    values
                        .bound(&db, &sql)
                        .and_then(|values| statement(&db, &sql, &values, &operation))
                };
                match result {
                    Ok(value) => Ok((true, to_lua(lua, &value)?)),
                    Err(why) => Ok((false, Value::String(lua.create_string(why.to_string())?))),
                }
            },
        )?,
    )?;
    table.set("sqlColumns", columns_primitive(lua, db)?)?;
    let kept = Arc::clone(db);
    table.set(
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
            let _counted = database_call(lua);
            let mut db = locked(&kept)?;
            let done = (|| -> anyhow::Result<()> {
                deadline(&db)?;
                let tx = db.transaction()?;
                for (sql, values) in list {
                    run(&tx, &sql, &values.bound(&tx, &sql)?)?;
                }
                tx.commit()?;
                Ok(())
            })();
            Ok(match done {
                Ok(()) => (true, None),
                Err(why) => (false, Some(why.to_string())),
            })
        })?,
    )?;
    Ok(())
}

/// `P.sqlColumns(name)`: true and the table's columns (nil when there is no such table), or
/// false and why.
fn columns_primitive(lua: &mlua::Lua, db: &Arc<Mutex<Connection>>) -> mlua::Result<mlua::Function> {
    let kept = Arc::clone(db);
    lua.create_function(move |lua, name: String| {
        let result = {
            let _counted = database_call(lua);
            let db = locked(&kept)?;
            columns(&db, &name)
        };
        match result {
            Ok(Some(list)) => Ok((true, to_lua(lua, &list)?)),
            Ok(None) => Ok((true, Value::Nil)),
            Err(why) => Ok((false, Value::String(lua.create_string(why.to_string())?))),
        }
    })
}

/// A statement's placeholder values.
struct Values {
    list: Vec<SqlValue>,
    /// The script's list did not say how many it holds, so nils at its end may be missing.
    open: bool,
}

impl Values {
    /// The values to run `sql` with: an open list's missing ones `NULL`.
    fn bound(self, db: &Connection, sql: &str) -> anyhow::Result<Vec<SqlValue>> {
        if self.open {
            return Ok(filled(db, sql, self.list)?);
        }
        Ok(self.list)
    }
}

/// A list of placeholder values as `database.lua` hands it over: `n` of them, holes nil, and
/// whether it is `open`.
fn values(lua: &mlua::Lua, params: &mlua::Table) -> mlua::Result<Values> {
    let n: Option<usize> = params.get("n")?;
    let list = (1..=n.unwrap_or(0))
        .map(|index| parameter(lua, params.raw_get(index)?))
        .collect::<mlua::Result<_>>()?;
    let open: Option<bool> = params.get("open")?;
    Ok(Values {
        list,
        open: open.unwrap_or(false),
    })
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

/// One `?` placeholder's value from a script.
fn parameter(lua: &mlua::Lua, value: Value) -> mlua::Result<SqlValue> {
    Ok(match value {
        Value::Nil => SqlValue::Null,
        Value::Boolean(yes) => SqlValue::Integer(i64::from(yes)),
        Value::Integer(whole) => SqlValue::Integer(whole),
        Value::Number(number) => SqlValue::Real(number),
        Value::String(text) => SqlValue::Text(text.to_str()?.to_owned()),
        other => {
            let json: serde_json::Value = romevi_script::from_lua(lua, other)?;
            return Err(mlua::Error::runtime(format!(
                "unsupported SQL parameter: {json}"
            )));
        }
    })
}

#[cfg(test)]
mod tests;
