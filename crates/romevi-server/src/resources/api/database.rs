// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Database` (`romevi-script/src/api/database.lua`): it hands the group's
//! statements to the resources' database (`store::database`) and its answers back. The group
//! checks its arguments and waits; an SQL error is handed back as text.

use crate::store::database::{
    Database, Fault, Job, Statement, Value as SqlValue, Wants,
    tables::{Table, portable_name},
};
use romevi_script::mlua::{self, IntoLuaMulti, LuaSerdeExt, MultiValue, Value};
use std::sync::Arc;

/// Adds the group's primitives to a resource's:
///
/// - `P.sqlType`: the database's word (`sqlite`, `mysql`, `postgres`).
/// - `P.sql(now, wants, sql, params)`, `P.sqlTransaction(now, statements)`,
///   `P.sqlColumns(now, name)` and `P.sqlCreate(now, name, columns)` each give the database a
///   job. With `now` they wait for it and return true and the answer; without, false and a
///   function that returns true and the answer once it is there, and false until then.
/// - `P.sqlName(name)`: why `name` is not one every database takes; nil when it is.
///
/// An answer is true and its value, or false and why there is none.
pub(in crate::resources) fn primitives(
    lua: &mlua::Lua,
    database: &Arc<Database>,
) -> mlua::Result<()> {
    let table = romevi_script::primitives(lua)?;
    table.set("sqlType", database.kind().word())?;
    let kept = Arc::clone(database);
    table.set(
        "sql",
        lua.create_function(
            move |lua, (now, wants, sql, params): (bool, String, String, mlua::Table)| {
                let wants = match wants.as_str() {
                    "scalar" => Wants::First,
                    "insert" => Wants::Id,
                    "execute" => Wants::Changed,
                    _ => Wants::Rows,
                };
                let statement = statement(lua, sql, &params)?;
                given(lua, &kept, (Job::One(wants, statement), now))
            },
        )?,
    )?;
    let kept = Arc::clone(database);
    table.set(
        "sqlTransaction",
        lua.create_function(move |lua, (now, statements): (bool, mlua::Table)| {
            let list = statements
                .sequence_values::<mlua::Table>()
                .map(|entry| {
                    let entry = entry?;
                    statement(lua, entry.get("sql")?, &entry.get("params")?)
                })
                .collect::<mlua::Result<Vec<_>>>()?;
            given(lua, &kept, (Job::Together(list), now))
        })?,
    )?;
    let kept = Arc::clone(database);
    table.set(
        "sqlColumns",
        lua.create_function(move |lua, (now, name): (bool, String)| {
            given(lua, &kept, (Job::Columns(name), now))
        })?,
    )?;
    let kept = Arc::clone(database);
    table.set(
        "sqlCreate",
        lua.create_function(move |lua, (now, name, columns): (bool, String, Value)| {
            match Table::described(name, romevi_script::from_lua(lua, columns)?) {
                Ok(table) => given(lua, &kept, (Job::Create(table), now)),
                Err(why) => (true, false, why).into_lua_multi(lua),
            }
        })?,
    )?;
    table.set(
        "sqlName",
        lua.create_function(|_, name: String| Ok(portable_name(&name).err()))?,
    )
}

/// Gives `job` to the database: its answer when it is wanted `now`, else what to take it with.
fn given(
    lua: &mlua::Lua,
    database: &Database,
    (job, now): (Job, bool),
) -> mlua::Result<MultiValue> {
    let _counted = romevi_script::figures::database_call(lua);
    if now {
        return answer(lua, database.now(job));
    }
    let ticket = database.ask(job);
    let take = lua.create_function(move |lua, ()| match ticket.take() {
        Some(answered) => answer(lua, answered),
        None => false.into_lua_multi(lua),
    })?;
    (false, take).into_lua_multi(lua)
}

/// `true` (it is there), whether it went well, and the value or why not.
fn answer(lua: &mlua::Lua, answered: Result<serde_json::Value, Fault>) -> mlua::Result<MultiValue> {
    match answered {
        Ok(value) => (true, true, to_lua(lua, &value)?).into_lua_multi(lua),
        Err(fault) => (true, false, fault.message()).into_lua_multi(lua),
    }
}

/// A statement and its placeholders' values as `database.lua` hands them over: `n` of them,
/// holes nil, and whether the list is `open`.
fn statement(lua: &mlua::Lua, sql: String, params: &mlua::Table) -> mlua::Result<Statement> {
    let n: Option<usize> = params.get("n")?;
    let values = (1..=n.unwrap_or(0))
        .map(|index| parameter(lua, params.raw_get(index)?))
        .collect::<mlua::Result<_>>()?;
    let open: Option<bool> = params.get("open")?;
    Ok(Statement {
        sql,
        values,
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
mod real_tests;
#[cfg(test)]
mod tests;
