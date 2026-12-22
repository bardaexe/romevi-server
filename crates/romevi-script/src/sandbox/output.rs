// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `print` and warnings in a server resource: one line for the server's console, through the
//! resource's queue. Never the process's own output.
use crate::runtime::{Outbound, Resource};
use mlua::{Function, MultiValue, Value};
use std::sync::Arc;

/// The most bytes of one printed line.
const LINE: usize = 2048;
/// The most entries waiting in a resource's queue.
const QUEUE: usize = 256;

/// Set the global `print` of the resource `name`.
pub(crate) fn install(resource: &Resource, name: &str) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    // Taken now: a script that replaces `tostring` later does not change what `print` writes.
    let tostring: Function = lua.globals().get("tostring")?;
    let state = Arc::clone(&resource.state);
    let owner = name.to_owned();
    let print = lua.create_function(move |_, values: MultiValue| {
        let mut line = String::new();
        for (index, value) in values.into_iter().enumerate() {
            if line.len() >= LINE {
                break;
            }
            if index > 0 {
                add(&mut line, " ");
            }
            add(&mut line, &text(&tostring, value)?);
        }
        let mut state = state
            .lock()
            .map_err(|error| mlua::Error::runtime(error.to_string()))?;
        if state.outgoing.len() >= QUEUE {
            return Err(mlua::Error::runtime("output queue limit"));
        }
        state.outgoing.push_back(Outbound::Log {
            resource: owner.clone(),
            message: line,
        });
        Ok(())
    })?;
    lua.globals().set("print", print)?;
    // Pluto's compile warnings and `warn(...)`: `warning: file.pluto:12: text`.
    let state = Arc::clone(&resource.state);
    let prefix = format!("{name}/");
    let owner = name.to_owned();
    resource.vm.on_warning(Box::new(move |warning| {
        let warning = warning.strip_prefix(&prefix).unwrap_or(&warning);
        let mut line = String::from("warning: ");
        add(&mut line, warning);
        if let Ok(mut state) = state.lock()
            && state.outgoing.len() < QUEUE
        {
            state.outgoing.push_back(Outbound::Log {
                resource: owner.clone(),
                message: line,
            });
        }
    }));
    Ok(())
}

/// One value as `print` writes it.
fn text(tostring: &Function, value: Value) -> mlua::Result<String> {
    Ok(match value {
        Value::Nil => "nil".to_owned(),
        Value::Boolean(value) => value.to_string(),
        Value::Integer(value) => value.to_string(),
        Value::Number(_) => tostring.call::<mlua::String>(value)?.to_string_lossy(),
        Value::String(value) => value.to_string_lossy(),
        Value::Table(table) => {
            let described = table
                .metatable()
                .map(|meta| meta.raw_get::<Value>("__tostring"))
                .transpose()?
                .is_some_and(|field| !field.is_nil());
            if described {
                tostring
                    .call::<mlua::String>(Value::Table(table))?
                    .to_string_lossy()
            } else {
                "<table>".to_owned()
            }
        }
        Value::Function(_) => "<function>".to_owned(),
        Value::Thread(_) => "<thread>".to_owned(),
        Value::UserData(_) | Value::LightUserData(_) => "<userdata>".to_owned(),
        Value::Error(_) => "<error>".to_owned(),
        _ => "<value>".to_owned(),
    })
}

/// Add `text` to `line`, control characters as spaces, while whole characters fit.
fn add(line: &mut String, text: &str) {
    for c in text.chars() {
        let c = if c.is_control() { ' ' } else { c };
        if line.len() + c.len_utf8() > LINE {
            return;
        }
        line.push(c);
    }
}
