// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Resource print output shares the bounded runtime queue, never process stdout.
use crate::runtime::{Outbound, Resource};
use mlua::{Function, MultiValue, Value};
use std::sync::Arc;

pub(crate) fn install(resource: &Resource, name: &str) -> mlua::Result<()> {
    let owner = name.to_owned();
    let state = Arc::clone(&resource.state);
    // Lua's own `tostring`, as the sandbox has it, taken now so that a script that assigns the
    // global does not change `print`. A value with `__tostring` (an object, a vector) is written
    // as it gives it (`Player 3 (Ana)`), and a float as Lua writes it (`2.0`). A plain table, a
    // function or a thread stays `<table>`, `<function>`, `<thread>`: no address reaches the log.
    let tostring: Function = resource.vm.lua.globals().get("tostring")?;
    resource.vm.lua.globals().set(
        "print",
        resource
            .vm
            .lua
            .create_function(move |_, values: MultiValue| {
                let mut message = String::new();
                for value in values {
                    if !message.is_empty() {
                        message.push(' ');
                    }
                    let shown = |value: Value| -> mlua::Result<String> {
                        Ok(tostring.call::<mlua::String>(value)?.to_string_lossy())
                    };
                    let text = match value {
                        Value::Nil => "nil".into(),
                        Value::Boolean(v) => v.to_string(),
                        Value::Integer(v) => v.to_string(),
                        Value::String(v) => v.to_string_lossy(),
                        number @ Value::Number(_) => shown(number)?,
                        Value::Table(table)
                            if table.metatable().is_some_and(|meta| {
                                meta.contains_key("__tostring").unwrap_or(false)
                            }) =>
                        {
                            shown(Value::Table(table))?
                        }
                        Value::Table(_) => "<table>".into(),
                        Value::Function(_) => "<function>".into(),
                        Value::Thread(_) => "<thread>".into(),
                        Value::UserData(_) | Value::LightUserData(_) => "<userdata>".into(),
                        Value::Error(_) => "<error>".into(),
                        Value::Other(_) => "<value>".into(),
                    };
                    for ch in text.chars() {
                        let ch = if ch.is_control() { ' ' } else { ch };
                        if message.len() + ch.len_utf8() > 2048 {
                            break;
                        }
                        message.push(ch);
                    }
                    if message.len() >= 2048 {
                        break;
                    }
                }
                let mut state = state
                    .lock()
                    .map_err(|e| mlua::Error::runtime(e.to_string()))?;
                if state.outgoing.len() >= 256 {
                    return Err(mlua::Error::runtime("output queue limit"));
                }
                state.outgoing.push_back(Outbound::Log {
                    resource: owner.clone(),
                    message,
                });
                Ok(())
            })?,
    )
}
