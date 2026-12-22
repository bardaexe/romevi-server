// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Database` (`romevi-script/src/api/database.lua`): SQL on the resources'
//! database, one statement or a transaction. The group checks its arguments; an SQL error is
//! handed back as text.

use super::storage::locked;
use crate::store::scripts::{deadline, run, statement};
use romevi_script::mlua::{self, LuaSerdeExt, Value};
use rusqlite::{Connection, types::Value as SqlValue};
use std::sync::{Arc, Mutex};

/// Add `P.sql` and `P.sqlTransaction` to a resource's primitives.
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
    )?;
    Ok(())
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
